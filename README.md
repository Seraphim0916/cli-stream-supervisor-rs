# CLI stream supervisor

Run a long-lived command with an inactivity deadline. Either stdout or stderr
activity resets the clock, including partial lines and binary output. The
supervisor passes both streams through and emits JSON Lines lifecycle events.
It uses the Rust standard library and local Unix commands.

## Run

Build with `cargo build --locked --offline`. Everything after `--` is passed
directly to the child. Use a separate event file to keep the event stream
apart from the child's stderr.

```sh
target/debug/cli-stream-supervisor-rs \
  --idle-ms 1000 --stall-ms 5000 --heartbeat-ms 500 --events events.jsonl \
  -- sh -c 'printf start; sleep 2; printf " done\n"'
```

By default, idle is 30 seconds, stall is 120 seconds, and the heartbeat
interval is 10 seconds. All intervals must be positive. Idle must precede
stall. The default event destination is stderr. File output appends.

```json
{"event":"idle","elapsed_ms":1010,"idle_ms":1007,"code":null}
```

Events include `started`, `heartbeat`, `idle`, `resumed` and a terminal
`completion`, `error` or `stall`. The terminal code follows the child exit
status, with 1 for a signal, 124 for a stall, and 125 for a launch or
supervision failure. Invalid options exit with 2. On Unix a stalled command
is launched in its own process group and the supervisor attempts group
termination, then reaps the direct child. Drain redirected output promptly.

## Terminal hooks

* `--hook ./on-event` runs one executable with the event name in
  `SUPERVISOR_EVENT` and the JSON record on stdin. The executable gets
  two seconds. Its output is discarded.
* `--webhook http://127.0.0.1:9000/event` sends the same record as an
  HTTP POST. Use a trusted local receiver. The endpoint requires an IP and
  port. There are no redirects or retries. Connection and I/O waits are
  bounded. Command arguments and output are absent from event payloads.
* Both hooks may be enabled. A failure emits `hook_error` with the original
  event name in `for` and preserves the exit code.

## Check

Use a recent stable Rust toolchain on Unix. Run `cargo test --locked --offline`
and `cargo clippy --locked --offline --all-targets -- -D warnings`.
The HTTP test uses an ephemeral loopback port. Command tests use the local
shell and temporary files.

MIT licensed. See [LICENSE](LICENSE).
