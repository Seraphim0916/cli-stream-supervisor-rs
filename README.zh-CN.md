<div align="center">

# cli-stream-supervisor-rs

<img src="docs/hero.zh-CN.png" alt="cli-stream-supervisor 监视子进程的 stdout 与 stderr，输出生命周期事件，并在命令不再有输出时将其终止" width="820"/>

[![license](https://img.shields.io/badge/license-MIT-blue)](LICENSE)
![rust](https://img.shields.io/badge/rust-edition%202024-orange)
![dependencies](https://img.shields.io/badge/dependencies-0-brightgreen)
![platform](https://img.shields.io/badge/platform-unix-lightgrey)

[English](README.md) · [繁體中文](README.zh-TW.md) · **简体中文** · [日本語](README.ja.md) · [한국어](README.ko.md)

</div>

## cli-stream-supervisor-rs 是什么？

cli-stream-supervisor-rs 给长时间运行的命令加上一道“无输出期限”。只要 stdout 或 stderr 有任何动静，计时就会归零，不完整的行和二进制输出也算。两路输出都原样转发，监督程序另外写出 JSON Lines 格式的生命周期事件，让脚本、调度器或其他智能体分得清“还在跑”和“卡住了”。它只用 Rust 标准库和本地的 Unix 命令。

## 快速上手

```sh
# 1. 构建（不需要下载任何 crate）
cargo build --locked --offline

# 2. 监督一个命令。`--` 之后的内容会原封不动交给子进程
target/debug/cli-stream-supervisor-rs \
  --idle-ms 1000 --stall-ms 5000 --heartbeat-ms 500 --events events.jsonl \
  -- sh -c 'printf start; sleep 2; printf " done\n"'

# 3. 查看事件
cat events.jsonl
```

子进程的输出会照常显示在终端里。`events.jsonl` 中每行一条记录：

```json
{"event":"idle","elapsed_ms":1010,"idle_ms":1007,"code":null}
```

加上 `--events` 可以把事件和子进程的 stderr 分开；不加的话，事件会写到 stderr。

## 选项

```text
cli-stream-supervisor-rs [--idle-ms 30000] [--stall-ms 120000] [--heartbeat-ms 10000]
                         [--events PATH] [--hook PROGRAM] [--webhook http://IP:PORT/path]
                         -- COMMAND [ARGS...]
```

| 选项 | 默认值 | 说明 |
|---|---|---|
| `--idle-ms N` | `30000` | 静默多久后发出一次 `idle` 事件。 |
| `--stall-ms N` | `120000` | 静默多久后终止命令。 |
| `--heartbeat-ms N` | `10000` | 子进程运行期间 `heartbeat` 事件的间隔。 |
| `--events PATH` | stderr | 把事件追加到文件；文件不存在时会自动创建。 |
| `--hook PROGRAM` | — | 出现终止事件时运行一个可执行文件。 |
| `--webhook URL` | — | 把终止事件以 POST 发送到 `http://IP:PORT/path`。 |
| `--help`、`-h` | — | 打印用法并以 0 退出。 |

所有间隔都必须是正整数，并且 idle 必须小于 stall。监督程序自身不读取任何环境变量。

## 事件

每条记录有四个字段：`event`、`elapsed_ms`（从启动算起）、`idle_ms`（从最后一次输出算起）、`code`（运行结束前一直是 `null`）。

| 事件 | 时机 |
|---|---|
| `started` | 子进程已启动。 |
| `heartbeat` | 子进程运行期间，每隔一个心跳间隔发出。 |
| `idle` | 超过 idle 阈值时发出，每段静默只发一次。 |
| `resumed` | `idle` 之后第一次出现输出。 |
| `completion` | 终止事件。子进程以 0 退出。 |
| `error` | 终止事件。子进程以非 0 退出，或监督过程失败。 |
| `stall` | 终止事件。超过 stall 阈值仍然没有输出。 |
| `hook_error` | hook 执行失败。原事件名放在 `for` 字段。 |

## 退出码

| 退出码 | 含义 |
|---|---|
| 子进程的退出码 | 监督程序直接沿用子进程的退出状态。 |
| `1` | 子进程被信号终止。 |
| `2` | 选项无效。 |
| `124` | 停滞：命令静默的时间达到 `--stall-ms`。 |
| `125` | 命令无法启动，或监督过程失败。 |

在 Unix 上，命令会在独立的进程组中启动。发生停滞时，监督程序会尝试终止整个进程组，再回收直接子进程。输出如果被重定向，请及时读走：读取端一旦停下，转发也会跟着阻塞。

## 终止事件 hook

只有 `stall`、`completion`、`error` 会触发 hook。

- `--hook ./on-event` 会运行一个可执行文件，事件名放在环境变量 `SUPERVISOR_EVENT` 中，JSON 记录通过 stdin 传入。它有两秒的运行时间，输出会被丢弃。
- `--webhook http://127.0.0.1:9000/event` 会把同一条记录以 HTTP POST 发出，`Content-Type` 为 `application/json`。端点必须是数字 IP 加端口（IPv6 要用方括号，例如 `http://[::1]:8012/notify`）。任何 2xx 状态码都视为送达。不跟随重定向、不重试，连接与 I/O 的等待上限都是两秒。请使用可信的本地接收端。
- 两者可以同时启用。失败时会发出 `hook_error`，退出码保持不变。

命令的参数和输出内容绝不会出现在事件内容中。

## 工作原理

两个读取线程分别以 8 KiB 为单位读取 stdout 与 stderr，再送入有容量上限的通道。主循环把每一块数据转发到对应的流、记录这次活动，然后检查计时：先看 stall，再看 idle，最后是 heartbeat。子进程退出后，监督程序最多等待一秒让两条管道关闭，才报告最终状态。这个 crate 禁用 `unsafe`，也没有任何依赖。

## 开发

请在 Unix 上使用较新的 stable 版 Rust 工具链。

```sh
cargo test --locked --offline
cargo clippy --locked --offline --all-targets -- -D warnings
```

HTTP 测试使用临时的回环端口；命令测试使用本地 shell 和临时文件。

## 许可证

MIT 许可证，详见 [LICENSE](LICENSE)。
