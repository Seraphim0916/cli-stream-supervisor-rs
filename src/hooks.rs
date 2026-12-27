use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::process::{Child, Command, Stdio};
use std::str::FromStr;
use std::time::{Duration, Instant};

const LIMIT: Duration = Duration::from_secs(2);

#[derive(Default)]
pub struct Hooks {
    pub program: Option<String>,
    pub webhook: Option<Endpoint>,
}

pub struct Endpoint(SocketAddr, String);

impl FromStr for Endpoint {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let url = value
            .strip_prefix("http://")
            .ok_or("expected http://IP:PORT/path")?;
        let (host, path) = url.split_once('/').unwrap_or((url, ""));
        if !path.bytes().all(|b| b.is_ascii_graphic() && b != b'#') {
            return Err("invalid webhook path".into());
        }
        Ok(Self(
            host.parse().map_err(|_| "expected IP:PORT")?,
            format!("/{path}"),
        ))
    }
}

impl Endpoint {
    fn post(&self, line: &str) -> io::Result<bool> {
        let mut conn = TcpStream::connect_timeout(&self.0, LIMIT)?;
        conn.set_write_timeout(Some(LIMIT))?;
        conn.set_read_timeout(Some(LIMIT))?;
        self.exchange(&mut conn, line)
    }

    fn exchange(&self, conn: &mut (impl Read + Write), line: &str) -> io::Result<bool> {
        let body = format!(
            "POST {} HTTP/1.1\r\nHost: {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{line}",
            self.1,
            self.0,
            line.len()
        );
        conn.write_all(body.as_bytes())?;
        let mut status = [0; 13];
        conn.read_exact(&mut status)?;
        Ok(status.starts_with(b"HTTP/1.")
            && &status[8..10] == b" 2"
            && status[10..12].iter().all(u8::is_ascii_digit)
            && status[12] == b' ')
    }
}

pub fn terminate(child: &mut Child) {
    #[cfg(unix)]
    let _ = Command::new("/bin/kill")
        .args(["-KILL", &format!("-{}", child.id())])
        .stderr(Stdio::null())
        .status();
    let _ = child.kill();
    let _ = child.wait();
}

fn invoke(program: &str, event: &str, line: &str) -> io::Result<bool> {
    let mut command = Command::new(program);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let mut child = command
        .env("SUPERVISOR_EVENT", event)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let sent = writeln!(child.stdin.take().unwrap(), "{line}").is_ok();
    let start = Instant::now();
    while start.elapsed() < LIMIT {
        if let Some(status) = child.try_wait()? {
            return Ok(sent && status.success());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    terminate(&mut child);
    Ok(false)
}

impl Hooks {
    pub fn notify(&self, event: &str, line: &str) -> bool {
        let local = self
            .program
            .as_ref()
            .is_none_or(|p| invoke(p, event, line).unwrap_or(false));
        let remote = self
            .webhook
            .as_ref()
            .is_none_or(|url| url.post(line).unwrap_or(false));
        local && remote
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn post_encodes_body_and_checks_status() {
        struct Wire {
            request: Vec<u8>,
            response: &'static [u8],
        }
        impl Read for Wire {
            fn read(&mut self, data: &mut [u8]) -> io::Result<usize> {
                self.response.read(data)
            }
        }
        impl Write for Wire {
            fn write(&mut self, data: &[u8]) -> io::Result<usize> {
                self.request.write(data)
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let endpoint: Endpoint = "http://127.0.0.1:8000/notify".parse().unwrap();
        let mut wire = Wire {
            request: vec![],
            response: b"HTTP/1.1 204 No Content\r\n",
        };
        assert!(endpoint.exchange(&mut wire, "{}").unwrap());
        assert!(wire.request.starts_with(b"POST /notify HTTP/1.1\r\n"));
        assert!(
            wire.request
                .ends_with(b"Content-Length: 2\r\nConnection: close\r\n\r\n{}")
        );
        wire.response = b"HTTP/1.1 500 Internal Error\r\n";
        assert!(!endpoint.exchange(&mut wire, "{}").unwrap());
    }

    #[test]
    fn rejects_header_injection_and_invalid_authority() {
        for url in [
            "http://127.0.0.1:80/x\r\nBad",
            "http://host/path",
            "file:///x",
        ] {
            assert!(url.parse::<Endpoint>().is_err());
        }
        assert!("http://[::1]:8012/notify".parse::<Endpoint>().is_ok());
    }
}
