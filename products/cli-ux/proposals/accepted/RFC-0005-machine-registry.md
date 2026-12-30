# RFC-0005 · 机器登记库

> **Status**: Accepted（→ ADR-044）
> **Date**: 2026-12-31
> **Product**: cli-ux
> **Source-PDR**: PDR-016

## Context

PDR-016 定了机器统一登记、项目关联使用、管理状态对所有项目同时生效。没有定：记录存在哪、怎样认出同一台机器、怎样判断在线与过期、
格式变化时怎么办。现有状态按 workspace 存放（ADR-034）；团队存储协议的版本由表结构与操作清单算出，任何改动都要求两端同时升级（ADR-042）。

## Goals

- 同一台机器在一个 `$POPSICLE_HOME` 下恰有一条记录，并发登记、改名、重启、拷贝目录后都成立。
- 一处改管理状态，所有项目同时可见。
- 说不清是否可用时不判为可用。
- 以后加入别的机器时，判定规则与数据结构不用重做。
- 不改团队存储协议。

非目标：名额、队列、执行器、远端上报。

## Proposed Design

```mermaid
flowchart LR
  A["项目 A（workspace_id）"] --> C["popsicle machine …"]
  B["项目 B（workspace_id）"] --> C
  U["HTTP API /v1/machines"] --> C
  C --> M["storage::machines"]
  M --> R[("$POPSICLE_HOME/machines.db")]
  M --> H["本机：系统标识、资源"]
```

1. **登记库** `$POPSICLE_HOME/machines.db`（SQLite，默认日志模式，写操作 `BEGIN IMMEDIATE`；不用 WAL，多个进程同时把新库切到 WAL 会直接报锁），两张表：
   `machines`（`id`、`host_key` 唯一、显示名、静态信息、管理状态与原因和时间、最近在线、观测值与观测时间）、
   `machine_projects`（`machine_id` + `workspace_id` 主键、项目名、关联时间）。
2. **身份**：`host_key` 是系统机器标识加固定前缀后的 SHA-256——macOS `IOPlatformUUID`、Linux `/etc/machine-id`（或 `/var/lib/dbus/machine-id`）、
   Windows `MachineGuid`。只存摘要，不输出。`id` 是首次登记时生成的 ULID，对外引用用它。
   Linux 上两个文件都没有时，用 `$POPSICLE_HOME/machine-key` 里随机生成的值。系统应有标识却读不到时报错，不兜底。
3. **登记**：同一个事务里按 `host_key` 查找，有就更新静态信息（给了名字才改名），没有才插入。管理状态与关联不变。
4. **观察**：本机执行 `register` / `list` / `show` 等命令时刷新自己那条记录的最近在线与观测值；读不到的值存空，展示为未知。别的机器的记录不动。
5. **在线**：由最近在线时间算出，超过 120 秒没有刷新就是失联；时间在未来超过同样长度也按失联处理。观测超过同样时长标为过期。
6. **可用判定**是一个纯函数：输入机器记录、当前项目是否关联、当前时间，输出全部原因（`retired`、`paused`、`offline`、`not_linked`）；没有原因才可接单。队列接单时复用它。
7. **引用**：命令默认指本机；用 `--machine <id|名字>` 指定别的记录，先按 `id` 再按名字，名字重复时报错并列出候选。
8. **格式版本**：`PRAGMA user_version`。库的版本比程序新时拒绝打开并提示升级；比程序旧时在打开时迁移。

## Alternatives

| 方案 | 否决理由 |
|---|---|
| 每个 workspace 的 `state.db` 加表 | 每个项目一份记录，违反「只登记一次」；改团队存储协议版本 |
| 写进 `global.json` | 整份读改写，没有事务，并发会丢更新 |
| 登记在团队服务端 | 断网时本机不知道自己能否接单；要先有新的信任决策 |
| 用主机名或只用随机文件识别 | 主机名会改会重复；随机文件随目录拷到别的机器后两台变一台 |

## Quality Attributes

- 一条 `machine` 命令只多几次本地读写与一两个系统命令。
- 引入的依赖：无（沿用 rusqlite、sha2；ULID 由 cli-ux 生成）。

## Intent & Decision Mapping

| 声明 | 层 | 落点 |
|---|---|---|
| 登记后恰有一条、管理状态不变 | machine.intent | `RegisterMachine` |
| 改名只改显示名 | machine.intent | `RenameMachine` |
| 可用判定 | machine.intent | `OfferMachineToProject` |
| 管理状态转移 | machine.intent | `PauseMachine` / `ResumeMachine` / `RetireMachine` |
| 登记库位置、身份、版本 | ADR-044 | Decision 1–7 |

## File Manifest

| Path | Change |
|---|---|
| `crates/storage/src/machines.rs`（新） | 登记库、身份、观察、可用判定 |
| `crates/cli-ux/src/machine.rs`（新） | 命令执行、JSON 与文字展示 |
| `crates/cli-ux/src/lib.rs`、`exec.rs`、`main.rs`、`i18n.rs` | 命令解析、分发、帮助 |
| `crates/cli-ux/src/serve/routes.rs`、`crates/api-spec/openapi.yaml` | `/v1/machines` 端点 |
| `intent-coder/guides/commands.md` | 命令说明 |
| `products/cli-ux/intents/machine.intent`（新） | 上表的 intent |

## 限制

- 同一台机器上不同的 `$POPSICLE_HOME`（例如两个系统用户）各有一份登记库，互相看不到。名额只能由其中一份管理，P2 引入名额时处理。
- 克隆的 Linux 虚拟机可能共用 `/etc/machine-id`；只有同时拷贝 `$POPSICLE_HOME` 时才会被当成同一台，需要重新生成系统标识。
- 容器里读到的内存总量可能是宿主机的。

Decision-Ref: ADR-044
