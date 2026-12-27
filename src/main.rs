#![forbid(unsafe_code)]

mod hooks;

use std::io::{self, Read, Write};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, SyncSender};
use std::time::{Duration, Instant};
use std::{env, fs, thread};

const USAGE: &str = "Usage: cli-stream-supervisor-rs [--idle-ms 30000] [--stall-ms 120000] \
[--heartbeat-ms 10000] [--events PATH] [--hook PROGRAM] [--webhook http://IP:PORT/path] \
-- COMMAND [ARGS...]";

struct Options {
    idle: Duration,
    stall: Duration,
    heartbeat: Duration,
    events: Box<dyn Write>,
    hooks: hooks::Hooks,
    command: Command,
}

fn options() -> Result<Options, String> {
    let mut args = env::args().skip(1);
    let mut idle = 30000;
    let mut stall = 120000;
    let mut heartbeat = 10000;
    let mut hooks = hooks::Hooks::default();
    let mut events: Box<dyn Write> = Box::new(io::stderr());
    loop {
        let key = args.next().ok_or(USAGE)?;
        if key == "--" {
            break;
        }
        if matches!(key.as_str(), "--help" | "-h") {
            println!("{USAGE}");
            std::process::exit(0);
        }
        let val = args.next().ok_or(USAGE)?;
        let millis = || val.parse::<u64>().ok().filter(|n| *n > 0).ok_or(USAGE);
        match key.as_str() {
            "--idle-ms" => idle = millis()?,
            "--stall-ms" => stall = millis()?,
            "--heartbeat-ms" => heartbeat = millis()?,
            "--events" => {
                events = Box::new(
                    fs::OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open(val)
                        .map_err(|e| e.to_string())?,
                )
            }
            "--hook" => hooks.program = Some(val),
            "--webhook" => hooks.webhook = Some(val.parse()?),
            _ => return Err(USAGE.into()),
        }
    }
    if idle >= stall {
        return Err("idle must be shorter than stall".into());
    }
    let mut command = Command::new(args.next().ok_or(USAGE)?);
    command
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    Ok(Options {
        idle: Duration::from_millis(idle),
        stall: Duration::from_millis(stall),
        heartbeat: Duration::from_millis(heartbeat),
        events,
        hooks,
        command,
    })
}

enum Pipe {
    Data(bool, Vec<u8>),
    Closed,
    Failed(io::Error),
}

fn pump(mut reader: impl Read + Send + 'static, stderr: bool, tx: SyncSender<Pipe>) {
    thread::spawn(move || {
        let mut buf = [0; 8192];
        loop {
            let msg = match reader.read(&mut buf) {
                Ok(0) => Pipe::Closed,
                Ok(n) => Pipe::Data(stderr, buf[..n].to_vec()),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => Pipe::Failed(e),
            };
            let done = !matches!(msg, Pipe::Data(..));
            if tx.send(msg).is_err() || done {
                break;
            }
        }
    });
}

struct Clock {
    start: Instant,
    activity: Instant,
    beat: Instant,
    idle: bool,
}

impl Clock {
    fn new(start: Instant) -> Self {
        Self {
            start,
            activity: start,
            beat: start,
            idle: false,
        }
    }

    fn record(&mut self, now: Instant) -> bool {
        self.activity = now;
        std::mem::take(&mut self.idle)
    }

    fn tick(&mut self, now: Instant, opt: &Options) -> Option<&'static str> {
        if now - self.activity >= opt.stall {
            return Some("stall");
        }
        if !self.idle && now - self.activity >= opt.idle {
            self.idle = true;
            return Some("idle");
        }
        if now - self.beat >= opt.heartbeat {
            self.beat = now;
            return Some("heartbeat");
        }
        None
    }

    fn emit(&self, opt: &mut Options, event: &str, code: Option<i32>) -> io::Result<()> {
        let now = Instant::now();
        let elapsed = (now - self.start).as_millis();
        let quiet = (now - self.activity).as_millis();
        let code = code.map_or_else(|| "null".to_owned(), |c| c.to_string());
        let line = format!(
            "{{\"event\":\"{event}\",\"elapsed_ms\":{elapsed},\"idle_ms\":{quiet},\"code\":{code}}}"
        );
        writeln!(opt.events, "{line}")?;
        opt.events.flush()?;
        if matches!(event, "stall" | "completion" | "error") && !opt.hooks.notify(event, &line) {
            writeln!(
                opt.events,
                "{{\"event\":\"hook_error\",\"for\":\"{event}\"}}"
            )?;
        }
        Ok(())
    }
}

fn monitor(
    opt: &mut Options,
    child: &mut std::process::Child,
    clock: &mut Clock,
) -> io::Result<i32> {
    let (tx, rx) = mpsc::sync_channel(32);
    pump(child.stdout.take().unwrap(), false, tx.clone());
    pump(child.stderr.take().unwrap(), true, tx);
    clock.emit(opt, "started", None)?;
    let mut open = 2;
    let mut status = None;
    let mut exited = Instant::now();
    loop {
        let wait = Duration::from_millis(10).min(opt.heartbeat);
        if open == 0 {
            thread::sleep(wait);
        } else if let Ok(msg) = rx.recv_timeout(wait) {
            match msg {
                Pipe::Data(err, data) => {
                    if clock.record(Instant::now()) {
                        clock.emit(opt, "resumed", None)?;
                    }
                    let out: &mut dyn Write = if err {
                        &mut io::stderr()
                    } else {
                        &mut io::stdout()
                    };
                    out.write_all(&data)?;
                    out.flush()?;
                }
                Pipe::Closed => open -= 1,
                Pipe::Failed(e) => return Err(e),
            }
        }
        if status.is_none() {
            status = child.try_wait()?;
            exited = Instant::now();
        }
        if let Some(result) = status {
            if open == 0 || exited.elapsed() >= Duration::from_secs(1) {
                return Ok(result.code().unwrap_or(1));
            }
        } else if let Some(event) = clock.tick(Instant::now(), opt) {
            if event == "stall" {
                return Err(io::ErrorKind::TimedOut.into());
            }
            clock.emit(opt, event, None)?;
        }
    }
}

fn main() {
    let mut opt = options().unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(2)
    });
    let mut clock = Clock::new(Instant::now());
    let outcome = opt.command.spawn().and_then(|mut child| {
        let result = monitor(&mut opt, &mut child, &mut clock);
        if result.is_err() && child.try_wait()?.is_none() {
            hooks::terminate(&mut child);
        }
        result
    });
    let (event, code) = match outcome {
        Ok(0) => ("completion", 0),
        Ok(n) => ("error", n),
        Err(e) if e.kind() == io::ErrorKind::TimedOut => ("stall", 124),
        Err(_) => ("error", 125),
    };
    if clock.emit(&mut opt, event, Some(code)).is_err() {
        std::process::exit(125);
    }
    std::process::exit(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silence_transitions_once_and_resets_on_output() {
        let opt = Options {
            idle: Duration::from_secs(2),
            heartbeat: Duration::from_secs(3),
            stall: Duration::from_secs(5),
            hooks: Default::default(),
            events: Box::new(io::sink()),
            command: Command::new("unused"),
        };
        let start = Instant::now();
        let t = |n| start + Duration::from_secs(n);
        let mut clock = Clock::new(start);
        assert_eq!(clock.tick(t(2), &opt), Some("idle"));
        assert_eq!(clock.tick(t(3), &opt), Some("heartbeat"));
        assert_eq!(clock.tick(t(4), &opt), None);
        assert!(clock.record(t(4)));
        assert!(!clock.record(t(5)));
        assert_eq!(clock.tick(t(10), &opt), Some("stall"));
    }
}
