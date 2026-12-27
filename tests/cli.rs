#![forbid(unsafe_code)]

use std::process::Command;

const PROGRAM: &str = env!("CARGO_BIN_EXE_cli-stream-supervisor-rs");

#[test]
fn usage() {
    let out = Command::new(PROGRAM).arg("--help").output().unwrap();
    assert!(out.status.success());
    assert!(
        String::from_utf8(out.stdout)
            .unwrap()
            .contains("--stall-ms")
    );
}

fn supervisor() -> Command {
    let mut cmd = Command::new(PROGRAM);
    cmd.args([
        "--idle-ms",
        "50",
        "--stall-ms",
        "1000",
        "--heartbeat-ms",
        "25",
    ]);
    cmd
}

#[test]
fn forwards_unterminated_bytes_and_tracks_activity() {
    let out = supervisor()
        .args(["--", "sh", "-c", "printf first; sleep 0.2; printf second"])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert_eq!(out.stdout, b"firstsecond");
    let events = String::from_utf8(out.stderr).unwrap();
    for event in ["started", "idle", "heartbeat", "resumed", "completion"] {
        assert!(
            events.contains(&format!("\"event\":\"{event}\"")),
            "{events}"
        );
    }
}

#[test]
fn dispatches_hooks_for_stalls_errors_and_success() {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("watch-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let script = dir.join("hook");
    fs::write(&script, "#!/bin/sh\ncat > \"$SUPERVISOR_EVENT\"\n").unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
    for (command, code, event) in [
        ("exit 7", 7, "error"),
        ("true", 0, "completion"),
        ("exec sleep 5", 124, "stall"),
    ] {
        let out = supervisor()
            .current_dir(&dir)
            .arg("--hook")
            .arg(&script)
            .args(["--", "sh", "-c", command])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(code));
        let line = fs::read_to_string(dir.join(event)).unwrap();
        assert!(line.contains(&format!("\"event\":\"{event}\"")));
        assert!(line.contains(&format!("\"code\":{code}")));
    }
}

#[test]
fn bad_hook_preserves_exit_status() {
    let out = supervisor()
        .args(["--hook", "./nonexistent-hook", "--", "sh", "-c", "exit 9"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(9));
    assert!(
        String::from_utf8(out.stderr)
            .unwrap()
            .contains("hook_error")
    );
}

#[test]
fn webhook_receives_terminal_event() {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/event", server.local_addr().unwrap());
    let mut child = supervisor()
        .args(["--webhook", &url, "--", "true"])
        .spawn()
        .unwrap();
    server.set_nonblocking(true).unwrap();
    let start = std::time::Instant::now();
    let (mut conn, _) = loop {
        match server.accept() {
            Ok(pair) => break pair,
            Err(e)
                if e.kind() == std::io::ErrorKind::WouldBlock && start.elapsed().as_secs() < 5 =>
            {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                panic!("webhook did not connect: {e}");
            }
        }
    };
    conn.set_nonblocking(false).unwrap();
    conn.set_read_timeout(Some(std::time::Duration::from_secs(2)))
        .unwrap();
    let mut stream = BufReader::new(&mut conn);
    let mut length = 0;
    for line in stream.by_ref().lines() {
        let line = line.unwrap();
        if line.is_empty() {
            break;
        }
        if let Some(n) = line.strip_prefix("Content-Length: ") {
            length = n.parse().unwrap();
        }
    }
    let mut data = vec![0; length];
    stream.read_exact(&mut data).unwrap();
    assert!(String::from_utf8(data).unwrap().contains("\"completion\""));
    conn.write_all(b"HTTP/1.1 204 No Content\r\n\r\n").unwrap();
    assert!(child.wait().unwrap().success());
}
