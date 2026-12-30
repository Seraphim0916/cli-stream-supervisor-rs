<div align="center">

# cli-stream-supervisor-rs

<img src="docs/hero.ja.png" alt="cli-stream-supervisor は子プロセスの stdout と stderr を監視してライフサイクルイベントを出力し、出力が途絶えたコマンドを停止する" width="820"/>

[![license](https://img.shields.io/badge/license-MIT-blue)](LICENSE)
![rust](https://img.shields.io/badge/rust-edition%202024-orange)
![dependencies](https://img.shields.io/badge/dependencies-0-brightgreen)
![platform](https://img.shields.io/badge/platform-unix-lightgrey)

[English](README.md) · [繁體中文](README.zh-TW.md) · [简体中文](README.zh-CN.md) · **日本語** · [한국어](README.ko.md)

</div>

## cli-stream-supervisor-rs とは？

cli-stream-supervisor-rs は、長時間動き続けるコマンドに「無出力の期限」を設けて実行します。stdout か stderr に何か出力があれば計測はリセットされます。行の途中までの出力やバイナリ出力も対象です。どちらのストリームもそのまま通過させ、あわせて JSON Lines 形式のライフサイクルイベントを書き出すので、スクリプトやスケジューラ、別のエージェントが「まだ動いている」のか「固まっている」のかを判別できます。使うのは Rust の標準ライブラリとローカルの Unix コマンドだけです。

## クイックスタート

```sh
# 1. ビルド（クレートのダウンロードは不要）
cargo build --locked --offline

# 2. コマンドを監視する。`--` より後ろはそのまま子プロセスに渡される
target/debug/cli-stream-supervisor-rs \
  --idle-ms 1000 --stall-ms 5000 --heartbeat-ms 500 --events events.jsonl \
  -- sh -c 'printf start; sleep 2; printf " done\n"'

# 3. イベントを確認する
cat events.jsonl
```

子プロセスの出力は通常どおり端末に表示されます。`events.jsonl` には 1 行に 1 レコードが記録されます。

```json
{"event":"idle","elapsed_ms":1010,"idle_ms":1007,"code":null}
```

`--events` を指定すると、イベントを子プロセスの stderr と分けて保存できます。指定しない場合、イベントは stderr に出力されます。

## オプション

```text
cli-stream-supervisor-rs [--idle-ms 30000] [--stall-ms 120000] [--heartbeat-ms 10000]
                         [--events PATH] [--hook PROGRAM] [--webhook http://IP:PORT/path]
                         -- COMMAND [ARGS...]
```

| オプション | 既定値 | 意味 |
|---|---|---|
| `--idle-ms N` | `30000` | 無出力がこの時間続くと `idle` イベントを 1 回出力します。 |
| `--stall-ms N` | `120000` | 無出力がこの時間続くとコマンドを停止します。 |
| `--heartbeat-ms N` | `10000` | 子プロセス実行中の `heartbeat` イベントの間隔。 |
| `--events PATH` | stderr | イベントをファイルに追記します。ファイルがなければ作成します。 |
| `--hook PROGRAM` | — | 終端イベントの発生時に実行ファイルを 1 つ起動します。 |
| `--webhook URL` | — | 終端イベントを `http://IP:PORT/path` に POST します。 |
| `--help`、`-h` | — | 使い方を表示して終了コード 0 で終了します。 |

間隔はすべて正の整数で指定し、idle は stall より短くする必要があります。スーパーバイザー自身が読み取る環境変数はありません。

## イベント

各レコードには `event`、`elapsed_ms`（起動からの経過）、`idle_ms`（最後の出力からの経過）、`code`（実行が終わるまでは `null`）の 4 つのフィールドがあります。

| イベント | 発生するタイミング |
|---|---|
| `started` | 子プロセスを起動したとき。 |
| `heartbeat` | 子プロセスの実行中、ハートビート間隔ごと。 |
| `idle` | idle のしきい値を超えたとき。無出力の期間ごとに 1 回だけ。 |
| `resumed` | `idle` のあとで最初の出力があったとき。 |
| `completion` | 終端イベント。子プロセスが 0 で終了。 |
| `error` | 終端イベント。子プロセスが 0 以外で終了、または監視に失敗。 |
| `stall` | 終端イベント。stall のしきい値まで出力がなかった。 |
| `hook_error` | フックが失敗。元のイベント名は `for` に入ります。 |

## 終了コード

| コード | 意味 |
|---|---|
| 子プロセスの終了コード | スーパーバイザーは子プロセスの終了ステータスをそのまま返します。 |
| `1` | 子プロセスがシグナルで終了した。 |
| `2` | オプションが不正。 |
| `124` | ストール。`--stall-ms` の間、出力がなかった。 |
| `125` | コマンドを起動できなかった、または監視に失敗した。 |

Unix では、コマンドは専用のプロセスグループで起動されます。ストール時にはグループ全体の終了を試みたうえで、直接の子プロセスを回収します。出力をリダイレクトしている場合は、速やかに読み出してください。読み手が止まると中継もブロックされます。

## 終端イベントのフック

フックが動くのは `stall`、`completion`、`error` のときだけです。

- `--hook ./on-event` は実行ファイルを 1 つ起動します。イベント名は環境変数 `SUPERVISOR_EVENT` に、JSON レコードは stdin に渡されます。実行時間は 2 秒までで、出力は破棄されます。
- `--webhook http://127.0.0.1:9000/event` は同じレコードを `Content-Type: application/json` の HTTP POST で送信します。エンドポイントは数値の IP とポートで指定します（IPv6 は `http://[::1]:8012/notify` のように角括弧で囲みます）。2xx のステータスであれば成功とみなします。リダイレクトも再試行も行わず、接続と I/O の待ち時間は 2 秒が上限です。信頼できるローカルの受信側を使ってください。
- 両方を同時に有効にできます。失敗すると `hook_error` を出力しますが、終了コードは変わりません。

コマンドの引数や出力内容がイベントのペイロードに含まれることはありません。

## 仕組み

2 本の読み取りスレッドが stdout と stderr を 8 KiB 単位で読み、容量に上限のあるチャネルへ送ります。メインループは受け取ったチャンクを対応するストリームへ転送し、アクティビティを記録してから時計を確認します。確認の順番は stall、idle、heartbeat です。子プロセスの終了後は、両方のパイプが閉じるのを最大 1 秒待ってから最終ステータスを報告します。このクレートは `unsafe` を禁止しており、依存クレートもありません。

## 開発

Unix 上で最近の stable 版 Rust ツールチェーンを使ってください。

```sh
cargo test --locked --offline
cargo clippy --locked --offline --all-targets -- -D warnings
```

HTTP のテストは一時的なループバックポートを使います。コマンドのテストはローカルのシェルと一時ファイルを使います。

## ライセンス

MIT ライセンスです。[LICENSE](LICENSE) をご覧ください。
