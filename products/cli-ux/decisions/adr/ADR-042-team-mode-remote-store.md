# ADR-042 · 团队模式：客户端引擎 + 远程状态库 + 状态文件同步

> **Status**: Accepted
> **Date**: 2026-12-03
> **Product**: cli-ux
> **Source-Issue**: PROJ-124（feature-arch-spec run 01M8Y3Z8N49M642X6GDH89Z6YT）
> **Source-RFC**: RFC-0004-team-mode-remote-store.md
> **Source-PDR**: PDR-013
> **Partially-Supersedes**: ADR-039 Decision 1（编号权威改为服务端状态库计数器，不做 `reservations`）、Decision 2（CI 证据，删除）、
> Decision 5–7（git 只读克隆不做；不可达报错与部署方式由本 ADR 重新定义）；ADR-040 Decision 10 中「不提供团队端点」
> **Related**: 不变量 CollabI14–CollabI18 · T-CU-0025

## Context

PDR-013：Mac 与开发机同时推进同一 workspace；引擎留在客户端，服务端托管状态；本机门禁可信；服务端 SQLite；已有状态导入；
systemd 用户服务部署。RFC-0004 比较了服务端执行命令、同步 db 文件、PostgreSQL 等方案。

## Decision

1. **存储操作清单单一来源**：`storage` 用一个宏定义所有读写操作，生成 `StateRead`、`StateWrite` trait、`StoreOp`（serde）与
   `apply_read` / `apply_write`（在 SQLite 连接上执行）。`SqliteStateDb` / `WriteTx` 与远程后端都实现这两个 trait；
   `LocalWorkspace` 的 `read` / `write` 闭包参数改为 `&dyn StateRead` / `&dyn StateWrite`，业务逻辑不改。行类型 derive serde。
2. **编号**：计数器只存在于服务端状态库 `meta` 表，`next_counter` 在远程事务内执行（CollabI15）。
3. **远程事务**（CollabI14）：`POST /v1/store/{ws}/tx` → `{tx}`；`POST /v1/store/{ws}/tx/{tx}` `{op}` → 结果；
   `POST …/commit` / `…/rollback`。服务端持 `BEGIN IMMEDIATE`；客户端出错、断开、30 秒无操作即回滚；同库并发写排队 ≤10 秒后
   409 `busy`。事务外单操作读：`POST /v1/store/{ws}/read`。客户端 `write()` 闭包返回 `Err` 时发 rollback。
4. **表结构版本**（CollabI17）：`storage::SCHEMA_VERSION`；`GET /v1/store/{ws}/info` → `{schema_version, data_version, server}`；
   每进程首次访问比较，不一致报 `team-schema`，next 说明升级哪一边。
5. **状态文件同步**（CollabI18）：范围 `artifacts/**`、`runs/*.evidence.json`。服务端存内容 + sha256 + 单调 `seq`；
   `GET /v1/store/{ws}/files?since=<seq>`、`GET|PUT /v1/store/{ws}/files/<path>`（`PUT` 带 `If-Match: <基线 sha|none>`，不符 409）。
   客户端 `<state_dir>/sync.json` 记游标与基线 sha；命令前拉取（本机未改才覆盖，否则 `sync-conflict`）、命令后推送（409 即冲突）；
   `popsicle team resolve <path> --keep mine|theirs`，另一份存 `<path>.theirs` / `<path>.mine`。
6. **不可达即失败**（CollabI16）：连接失败 → `team-unreachable`（next：`ssh -N -L …` 与 `popsicle team status`）；401 → `team-auth`；
   不写本机状态库，不排队。
7. **门禁证据**：客户端本机执行门禁，证据文件按 Decision 5 上传；不核对 CI。删除 `CollabI11CiEvidenceMatchesHeadSha`。
8. **连接配置**：`popsicle team connect <url> [--token <t>]` → `<state_dir>/team.json`；令牌存 `$POPSICLE_HOME/team-tokens.json`（0600），
   `POPSICLE_TEAM_TOKEN` 优先。connect：本机有状态库而服务端无此 workspace → 报错（先在服务端导入）；服务端已有 → 本机库改名
   `state.db.before-team`；双方皆空 → 在服务端创建（`POST /v1/store/{ws}`）。`team status`、`team disconnect`、`team resolve`。
   `doctor` 报告团队模式与连通性。
9. **身份与审计**：`Authorization: Bearer <token>`（令牌属于人）；请求头 `Popsicle-Session`、`Popsicle-Host`；服务端记审计。
10. **本地 daemon**：团队模式下照常服务网页 UI，变更通知轮询 `info.data_version`。
11. **合约**：`crates/api-spec/store.yaml` 描述存储 API；`api-spec` 导出存储合约测试，`POPSICLE_STORE_URL` / `POPSICLE_STORE_TOKEN`
    指向任意实现；公开 CI 用测试内最小宿主（`storage::remote::Host` + axum）跑。`storage::remote::Host`（事务租约、操作执行、文件存储）
    在公开仓库；多 workspace、令牌管理、审计、导入、备份、部署在 `popsicle-team`。

## File Manifest

| Path | Change |
|---|---|
| `crates/storage/src/ops.rs`（新） | 操作清单宏、`StoreOp`、`apply_*`、`SCHEMA_VERSION` |
| `crates/storage/src/sqlite.rs` | 改为实现 `StateRead` / `StateWrite` |
| `crates/storage/src/remote/`（新） | 远程后端客户端、`Host`（事务租约 + 文件存储） |
| `crates/cli-ux/src/workspace.rs` | `StateBackend` 增加远程；同步钩子 |
| `crates/cli-ux/src/team.rs`（新） | `team connect/status/disconnect/resolve`、文件同步 |
| `crates/cli-ux/src/serve/` | 团队模式变更通知 |
| `crates/api-spec/store.yaml`、`src/store_contract.rs`（新） | 存储 API 与合约测试 |
| `products/cli-ux/intents/collaboration.intent` | `CollabI14`–`CollabI18`，删 `CollabI11` |
| `popsicle-team`（私有仓库） | 生产服务端、导入、备份、systemd |

## Consequences

- 个人版行为不变；团队模式是同一引擎换后端。
- 服务端不懂 pipeline 业务，升级 popsicle 时只要表结构版本不变就无需改服务端；版本变化时两边一起升级。
- 每条写命令多几次网络往返；验收记录实测耗时。
- worktree 路径是机器本地的，另一台机器上显示但不可用（只读信息）。

## Approval

- **Status**: Accepted
- **Approved by**: PROJ-124 feature-arch-spec run 01M8Y3Z8N49M642X6GDH89Z6YT adr stage（用户 2026-12-03 裁决方案，代批）
