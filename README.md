<div align="center">

# cli-stream-supervisor-rs

<img src="docs/hero.png" alt="cli-stream-supervisor watches a child command's stdout and stderr, emits lifecycle events, and stops the command when it goes silent" width="820"/>

[![license](https://img.shields.io/badge/license-MIT-blue)](LICENSE)
![rust](https://img.shields.io/badge/rust-edition%202024-orange)
![dependencies](https://img.shields.io/badge/dependencies-0-brightgreen)
![platform](https://img.shields.io/badge/platform-unix-lightgrey)

**English** · [繁體中文](README.zh-TW.md) · [简体中文](README.zh-CN.md) · [日本語](README.ja.md) · [한국어](README.ko.md)

</div>

## What is cli-stream-supervisor-rs?

cli-stream-supervisor-rs runs a long-lived command under an inactivity deadline. Any activity on stdout or stderr resets the clock, including partial lines and binary output. Both streams pass through unchanged, and the supervisor writes JSON Lines lifecycle events so a script, a scheduler or another agent can tell "still working" from "hung". It uses only the Rust standard library and local Unix commands.

## Quick start

```sh
# 1. Build (no crates to download)
cargo build --locked --offline

# 2. Supervise a command. Everything after `--` goes to the child untouched
target/debug/cli-stream-supervisor-rs \
  --idle-ms 1000 --stall-ms 5000 --heartbeat-ms 500 --events events.jsonl \
  -- sh -c 'printf start; sleep 2; printf " done\n"'

# 3. Read the events
cat events.jsonl
```

The child's output appears on your terminal as usual. `events.jsonl` holds one record per line:

```json
{"event":"idle","elapsed_ms":1010,"idle_ms":1007,"code":null}
```

Use `--events` to keep the event stream apart from the child's stderr. Without it, events go to stderr.

## Options

```text
cli-stream-supervisor-rs [--idle-ms 30000] [--stall-ms 120000] [--heartbeat-ms 10000]
                         [--events PATH] [--hook PROGRAM] [--webhook http://IP:PORT/path]
                         -- COMMAND [ARGS...]
```

| Option | Default | Meaning |
|---|---|---|
| `--idle-ms N` | `30000` | Silence after which one `idle` event is emitted. |
| `--stall-ms N` | `120000` | Silence after which the command is stopped. |
| `--heartbeat-ms N` | `10000` | Interval between `heartbeat` events while the child runs. |
| `--events PATH` | stderr | Append events to a file. The file is created if missing. |
| `--hook PROGRAM` | — | Run one executable on a terminal event. |
| `--webhook URL` | — | POST a terminal event to `http://IP:PORT/path`. |
| `--help`, `-h` | — | Print the usage line and exit 0. |

All intervals must be positive integers, and idle must be shorter than stall. The supervisor reads no environment variables of its own.

## Events

Each record has four fields: `event`, `elapsed_ms` (since launch), `idle_ms` (since the last output) and `code` (`null` until the run ends).

| Event | When |
|---|---|
| `started` | The child was launched. |
| `heartbeat` | Every heartbeat interval while the child is running. |
| `idle` | Once per quiet period, when the idle threshold passes. |
| `resumed` | The first output after an `idle`. |
| `completion` | Terminal. The child exited with 0. |
| `error` | Terminal. The child exited non-zero, or supervision failed. |
| `stall` | Terminal. The stall threshold passed with no output. |
| `hook_error` | A hook failed. The original event name is in `for`. |

## Exit codes

| Code | Meaning |
|---|---|
| child's code | The supervisor exits with the child's own exit status. |
| `1` | The child was ended by a signal. |
| `2` | Invalid options. |
| `124` | Stall: the command was silent for `--stall-ms`. |
| `125` | The command could not be launched, or supervision failed. |

On Unix the command is launched in its own process group. On a stall the supervisor attempts to end the whole group, then reaps the direct child. Drain redirected output promptly: a reader that stops reading will block the passthrough.

## Terminal hooks

Hooks fire only for `stall`, `completion` and `error`.

- `--hook ./on-event` runs one executable with the event name in `SUPERVISOR_EVENT` and the JSON record on stdin. It gets two seconds, and its output is discarded.
- `--webhook http://127.0.0.1:9000/event` sends the same record as an HTTP POST with `Content-Type: application/json`. The endpoint must be a numeric IP and port (IPv6 in brackets, such as `http://[::1]:8012/notify`). Any 2xx status counts as delivered. There are no redirects and no retries, and connection and I/O waits are bounded at two seconds. Use a trusted local receiver.
- Both may be enabled. A failure emits `hook_error` and leaves the exit code unchanged.

Command arguments and command output never appear in event payloads.

## How it works

Two reader threads pump stdout and stderr in 8 KiB chunks into a bounded channel. The main loop forwards each chunk to the matching stream, records the activity, and checks the clock: stall first, then idle, then heartbeat. After the child exits, the supervisor waits up to one second for both pipes to close before it reports the final status. The crate forbids `unsafe` code and has no dependencies.

## Development

Use a recent stable Rust toolchain on Unix.

```sh
cargo test --locked --offline
cargo clippy --locked --offline --all-targets -- -D warnings
```

The HTTP test uses an ephemeral loopback port. Command tests use the local shell and temporary files.

## License

MIT. See [LICENSE](LICENSE).
