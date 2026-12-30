<div align="center">

# cli-stream-supervisor-rs

<img src="docs/hero.ko.png" alt="cli-stream-supervisor는 자식 프로세스의 stdout과 stderr를 지켜보며 수명 주기 이벤트를 내보내고, 출력이 끊긴 명령을 중지한다" width="820"/>

[![license](https://img.shields.io/badge/license-MIT-blue)](LICENSE)
![rust](https://img.shields.io/badge/rust-edition%202024-orange)
![dependencies](https://img.shields.io/badge/dependencies-0-brightgreen)
![platform](https://img.shields.io/badge/platform-unix-lightgrey)

[English](README.md) · [繁體中文](README.zh-TW.md) · [简体中文](README.zh-CN.md) · [日本語](README.ja.md) · **한국어**

</div>

## cli-stream-supervisor-rs란?

cli-stream-supervisor-rs는 오래 실행되는 명령에 "무출력 기한"을 걸어 실행합니다. stdout이나 stderr에 무엇이든 출력되면 타이머가 초기화됩니다. 줄이 끝나지 않은 출력이나 바이너리 출력도 마찬가지입니다. 두 스트림은 그대로 전달되고, 감독 프로그램은 JSON Lines 형식의 수명 주기 이벤트를 따로 기록합니다. 덕분에 스크립트나 스케줄러, 다른 에이전트가 "아직 작업 중"인지 "멈췄는지"를 구분할 수 있습니다. Rust 표준 라이브러리와 로컬 Unix 명령만 사용합니다.

## 빠른 시작

```sh
# 1. 빌드 (내려받을 크레이트 없음)
cargo build --locked --offline

# 2. 명령을 감독합니다. `--` 뒤의 내용은 그대로 자식 프로세스에 전달됩니다
target/debug/cli-stream-supervisor-rs \
  --idle-ms 1000 --stall-ms 5000 --heartbeat-ms 500 --events events.jsonl \
  -- sh -c 'printf start; sleep 2; printf " done\n"'

# 3. 이벤트를 확인합니다
cat events.jsonl
```

자식 프로세스의 출력은 평소처럼 터미널에 나타납니다. `events.jsonl`에는 한 줄에 레코드 하나가 기록됩니다.

```json
{"event":"idle","elapsed_ms":1010,"idle_ms":1007,"code":null}
```

`--events`를 쓰면 이벤트를 자식 프로세스의 stderr와 분리할 수 있습니다. 지정하지 않으면 이벤트는 stderr로 나갑니다.

## 옵션

```text
cli-stream-supervisor-rs [--idle-ms 30000] [--stall-ms 120000] [--heartbeat-ms 10000]
                         [--events PATH] [--hook PROGRAM] [--webhook http://IP:PORT/path]
                         -- COMMAND [ARGS...]
```

| 옵션 | 기본값 | 의미 |
|---|---|---|
| `--idle-ms N` | `30000` | 이 시간 동안 출력이 없으면 `idle` 이벤트를 한 번 내보냅니다. |
| `--stall-ms N` | `120000` | 이 시간 동안 출력이 없으면 명령을 중지합니다. |
| `--heartbeat-ms N` | `10000` | 자식 프로세스 실행 중 `heartbeat` 이벤트의 간격입니다. |
| `--events PATH` | stderr | 이벤트를 파일에 이어 씁니다. 파일이 없으면 만듭니다. |
| `--hook PROGRAM` | — | 종료 이벤트가 발생하면 실행 파일 하나를 실행합니다. |
| `--webhook URL` | — | 종료 이벤트를 `http://IP:PORT/path`로 POST합니다. |
| `--help`, `-h` | — | 사용법을 출력하고 0으로 종료합니다. |

모든 간격은 양의 정수여야 하고, idle은 stall보다 짧아야 합니다. 감독 프로그램 자체는 환경 변수를 읽지 않습니다.

## 이벤트

각 레코드에는 `event`, `elapsed_ms`(시작 이후 경과 시간), `idle_ms`(마지막 출력 이후 경과 시간), `code`(실행이 끝나기 전까지 `null`) 네 필드가 있습니다.

| 이벤트 | 발생 시점 |
|---|---|
| `started` | 자식 프로세스를 시작했을 때. |
| `heartbeat` | 자식 프로세스가 실행되는 동안 하트비트 간격마다. |
| `idle` | idle 임계값을 넘었을 때. 무출력 구간마다 한 번만. |
| `resumed` | `idle` 이후 처음으로 출력이 나왔을 때. |
| `completion` | 종료 이벤트. 자식 프로세스가 0으로 종료. |
| `error` | 종료 이벤트. 자식 프로세스가 0이 아닌 코드로 종료했거나 감독에 실패. |
| `stall` | 종료 이벤트. stall 임계값까지 출력이 없었음. |
| `hook_error` | 훅이 실패. 원래 이벤트 이름은 `for`에 들어갑니다. |

## 종료 코드

| 코드 | 의미 |
|---|---|
| 자식의 종료 코드 | 감독 프로그램은 자식 프로세스의 종료 상태를 그대로 돌려줍니다. |
| `1` | 자식 프로세스가 시그널로 종료되었습니다. |
| `2` | 옵션이 잘못되었습니다. |
| `124` | 스톨: `--stall-ms` 동안 출력이 없었습니다. |
| `125` | 명령을 시작하지 못했거나 감독에 실패했습니다. |

Unix에서는 명령이 별도의 프로세스 그룹에서 시작됩니다. 스톨이 발생하면 감독 프로그램은 그룹 전체의 종료를 시도한 뒤 직접 자식 프로세스를 회수합니다. 출력을 리다이렉트했다면 지체 없이 읽어 가세요. 읽는 쪽이 멈추면 전달도 막힙니다.

## 종료 이벤트 훅

훅은 `stall`, `completion`, `error`에서만 실행됩니다.

- `--hook ./on-event`는 실행 파일 하나를 실행합니다. 이벤트 이름은 환경 변수 `SUPERVISOR_EVENT`로, JSON 레코드는 stdin으로 전달됩니다. 실행 시간은 2초로 제한되며 출력은 버려집니다.
- `--webhook http://127.0.0.1:9000/event`는 같은 레코드를 `Content-Type: application/json`인 HTTP POST로 보냅니다. 엔드포인트는 숫자 IP와 포트여야 합니다(IPv6는 `http://[::1]:8012/notify`처럼 대괄호로 감쌉니다). 2xx 상태 코드면 전달된 것으로 봅니다. 리다이렉트를 따라가지 않고 재시도하지 않으며, 연결과 I/O 대기는 2초로 제한됩니다. 신뢰할 수 있는 로컬 수신 측을 사용하세요.
- 둘을 함께 켤 수 있습니다. 실패하면 `hook_error`를 내보내며 종료 코드는 바뀌지 않습니다.

명령의 인자와 출력 내용은 이벤트 페이로드에 절대 포함되지 않습니다.

## 동작 방식

읽기 스레드 두 개가 stdout과 stderr를 8 KiB 단위로 읽어 용량이 제한된 채널로 보냅니다. 메인 루프는 받은 조각을 해당 스트림으로 전달하고 활동을 기록한 다음 시계를 확인합니다. 확인 순서는 stall, idle, heartbeat입니다. 자식 프로세스가 종료되면 두 파이프가 닫히기를 최대 1초 기다린 뒤 최종 상태를 보고합니다. 이 크레이트는 `unsafe` 코드를 금지하며 의존성이 없습니다.

## 개발

Unix에서 최신 stable Rust 툴체인을 사용하세요.

```sh
cargo test --locked --offline
cargo clippy --locked --offline --all-targets -- -D warnings
```

HTTP 테스트는 임시 루프백 포트를 사용합니다. 명령 테스트는 로컬 셸과 임시 파일을 사용합니다.

## 라이선스

MIT 라이선스입니다. [LICENSE](LICENSE)를 참고하세요.
