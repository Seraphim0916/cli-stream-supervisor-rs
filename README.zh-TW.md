<div align="center">

# cli-stream-supervisor-rs

<img src="docs/hero.zh-TW.png" alt="cli-stream-supervisor 監看子行程的 stdout 與 stderr、輸出生命週期事件，並在指令不再有輸出時將它終止" width="820"/>

[![license](https://img.shields.io/badge/license-MIT-blue)](LICENSE)
![rust](https://img.shields.io/badge/rust-edition%202024-orange)
![dependencies](https://img.shields.io/badge/dependencies-0-brightgreen)
![platform](https://img.shields.io/badge/platform-unix-lightgrey)

[English](README.md) · **繁體中文** · [简体中文](README.zh-CN.md) · [日本語](README.ja.md) · [한국어](README.ko.md)

</div>

## cli-stream-supervisor-rs 是什麼？

cli-stream-supervisor-rs 替長時間執行的指令加上一道「無輸出期限」。只要 stdout 或 stderr 有任何動靜，計時就會歸零，不完整的行和二進位輸出也算。兩條串流都原樣轉送，監督程式另外寫出 JSON Lines 格式的生命週期事件，讓腳本、排程器或其他代理分得出「還在跑」和「卡住了」。它只用 Rust 標準函式庫和本機的 Unix 指令。

## 快速上手

```sh
# 1. 建置（不需要下載任何 crate）
cargo build --locked --offline

# 2. 監督一個指令。`--` 之後的內容會原封不動交給子行程
target/debug/cli-stream-supervisor-rs \
  --idle-ms 1000 --stall-ms 5000 --heartbeat-ms 500 --events events.jsonl \
  -- sh -c 'printf start; sleep 2; printf " done\n"'

# 3. 查看事件
cat events.jsonl
```

子行程的輸出會照常出現在終端機上。`events.jsonl` 裡每行一筆紀錄：

```json
{"event":"idle","elapsed_ms":1010,"idle_ms":1007,"code":null}
```

加上 `--events` 可以把事件和子行程的 stderr 分開；沒加的話，事件會寫到 stderr。

## 選項

```text
cli-stream-supervisor-rs [--idle-ms 30000] [--stall-ms 120000] [--heartbeat-ms 10000]
                         [--events PATH] [--hook PROGRAM] [--webhook http://IP:PORT/path]
                         -- COMMAND [ARGS...]
```

| 選項 | 預設值 | 說明 |
|---|---|---|
| `--idle-ms N` | `30000` | 靜默多久後送出一次 `idle` 事件。 |
| `--stall-ms N` | `120000` | 靜默多久後終止指令。 |
| `--heartbeat-ms N` | `10000` | 子行程執行期間 `heartbeat` 事件的間隔。 |
| `--events PATH` | stderr | 把事件附加到檔案；檔案不存在時會自動建立。 |
| `--hook PROGRAM` | — | 發生終結事件時執行一支程式。 |
| `--webhook URL` | — | 把終結事件以 POST 送到 `http://IP:PORT/path`。 |
| `--help`、`-h` | — | 印出用法後以 0 結束。 |

所有間隔都必須是正整數，而且 idle 必須比 stall 短。監督程式本身不讀取任何環境變數。

## 事件

每筆紀錄有四個欄位：`event`、`elapsed_ms`（從啟動算起）、`idle_ms`（從最後一次輸出算起）、`code`（執行結束前都是 `null`）。

| 事件 | 時機 |
|---|---|
| `started` | 子行程已啟動。 |
| `heartbeat` | 子行程執行期間，每隔一個心跳間隔送出。 |
| `idle` | 超過 idle 門檻時送出，每段靜默只送一次。 |
| `resumed` | `idle` 之後第一次出現輸出。 |
| `completion` | 終結事件。子行程以 0 結束。 |
| `error` | 終結事件。子行程以非 0 結束，或監督過程失敗。 |
| `stall` | 終結事件。超過 stall 門檻仍然沒有輸出。 |
| `hook_error` | hook 執行失敗。原本的事件名稱放在 `for` 欄位。 |

## 結束碼

| 結束碼 | 意義 |
|---|---|
| 子行程的結束碼 | 監督程式直接沿用子行程的結束狀態。 |
| `1` | 子行程被訊號終止。 |
| `2` | 選項無效。 |
| `124` | 停滯：指令靜默的時間達到 `--stall-ms`。 |
| `125` | 指令無法啟動，或監督過程失敗。 |

在 Unix 上，指令會在自己的行程群組中啟動。發生停滯時，監督程式會嘗試終止整個群組，再回收直接子行程。輸出若被重新導向，請盡快讀走：讀取端一旦停下來，轉送也會跟著卡住。

## 終結事件 hook

只有 `stall`、`completion`、`error` 會觸發 hook。

- `--hook ./on-event` 會執行一支程式，事件名稱放在環境變數 `SUPERVISOR_EVENT`，JSON 紀錄從 stdin 傳入。程式有兩秒可以執行，輸出會被丟棄。
- `--webhook http://127.0.0.1:9000/event` 會把同一筆紀錄以 HTTP POST 送出，`Content-Type` 為 `application/json`。端點必須是數字 IP 加連接埠（IPv6 要用方括號，例如 `http://[::1]:8012/notify`）。任何 2xx 狀態碼都視為送達。不跟隨重新導向、不重試，連線與 I/O 的等待上限都是兩秒。請使用可信任的本機接收端。
- 兩者可以同時啟用。失敗時會送出 `hook_error`，結束碼維持不變。

指令的引數和輸出內容絕不會出現在事件內容裡。

## 運作方式

兩條讀取執行緒各自以 8 KiB 為單位讀取 stdout 與 stderr，再送進有容量上限的通道。主迴圈把每一塊資料轉送到對應的串流、記錄這次活動，然後檢查計時：先看 stall，再看 idle，最後是 heartbeat。子行程結束後，監督程式最多等一秒讓兩條管線關閉，才回報最終狀態。這個 crate 禁用 `unsafe`，也沒有任何相依套件。

## 開發

請在 Unix 上使用近期的 stable 版 Rust 工具鏈。

```sh
cargo test --locked --offline
cargo clippy --locked --offline --all-targets -- -D warnings
```

HTTP 測試使用臨時的 loopback 連接埠；指令測試使用本機 shell 和暫存檔。

## 授權

MIT 授權，詳見 [LICENSE](LICENSE)。
