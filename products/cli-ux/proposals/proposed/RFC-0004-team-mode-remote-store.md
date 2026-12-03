# RFC-0004 · 团队模式的技术形态：远程状态库与状态文件同步

> **Status**: Accepted（→ ADR-042）
> **Date**: 2026-12-03
> **Product**: cli-ux
> **Source-PDR**: PDR-013

## Problem

PDR-013 定了「引擎在客户端、服务端托管状态」。没有定：引擎怎么在不改业务逻辑的前提下换掉本地 SQLite；远程事务的边界与失败语义；
阶段文档与证据文件（agent 直接用编辑器改的本地文件）如何跨机器可见；版本、认证、连接配置放哪；公开仓库与 popsicle-team 的分界。

## 现状（事实）

- 引擎所有状态读写都经 `storage::sqlite`：读约 20 个（`StateRead`），写约 22 个（`WriteTx`），每次操作在一个
  `db.write(|tx| …)`（`BEGIN IMMEDIATE`）里完成；门禁在写事务**之外**运行，写事务里只做短小的状态迁移与复核（`stage-moved`）。
- 状态目录内容：`state.db`、`runs/<run_id>.evidence.json`、`artifacts/<run_id>/`（阶段文档与门禁日志）、`cache/`（intent-coder 模块）、
  `telemetry/`、`roots.json`（本机 checkout 与 worktree）。
- 本地 daemon（`popsicle serve`）的变更通知靠 `PRAGMA data_version` 轮询。

## Proposed Design

1. **操作清单只写一处**：`storage` 用一个宏定义全部读写操作（名字、参数、返回类型），同时生成：
   `StateRead` / `StateWrite` trait、可序列化的 `StoreOp` 枚举、在 SQLite 连接上执行 `StoreOp` 的函数。
   本地后端与远程后端都实现这两个 trait；服务端收到 `StoreOp` 就调用同一个执行函数。引擎代码只把 `&SqliteStateDb` / `&WriteTx`
   换成 trait 对象，业务逻辑不变。行类型加 `Serialize`/`Deserialize`。
2. **远程事务**：`POST /v1/store/{ws}/tx` 开事务（服务端持有该库的 `BEGIN IMMEDIATE`），`POST …/tx/{id}` 执行一个操作，
   `…/commit`、`…/rollback` 结束。客户端出错或断开、或 30 秒没有下一个操作，服务端回滚并丢弃事务。
   同一 workspace 同时只有一个写事务（与 SQLite 语义一致），其它请求排队至多 10 秒后返回 409 `busy`。
   事务外的读用 `POST /v1/store/{ws}/read`（单操作快照读）。
3. **编号**：计数器就在服务端状态库的 `meta` 表里，`next_counter` 是事务内操作，自然跨机器唯一。
4. **版本**：`storage::SCHEMA_VERSION`；`GET /v1/store/{ws}/info` 返回服务端的表结构版本与 `data_version`。
   客户端每个进程第一次访问时比较，不同即报错（提示升级哪一边），不做兼容。
5. **状态文件同步**：只同步 `artifacts/**` 与 `runs/*.evidence.json`。
   - 服务端为每个文件存内容、sha256 与单调递增的 `seq`；`GET /v1/store/{ws}/files?since=<seq>` 返回变更清单，
     `GET/PUT /v1/store/{ws}/files/<path>` 读写内容，`PUT` 带 `If-Match: <基线 sha 或 none>`，基线不符返回 409。
   - 客户端在本机状态目录保留文件副本，并在 `sync.json` 记录游标与每个文件的基线 sha。
   - **每条命令执行前拉取**：服务端变更的文件，本机未改过（sha 等于基线）就覆盖；本机也改过则保留本机、报 `sync-conflict`。
   - **每条命令执行后推送**：sha 与基线不同的本机文件 `PUT`；409 即冲突。冲突用 `popsicle team resolve <path> --keep mine|theirs` 解决，
     另一份保存为 `<path>.theirs` / `<path>.mine` 供对比。
6. **不可达即失败**：团队模式下连接失败、401、表结构不一致都返回 `team-unreachable` / `team-auth` / `team-schema` 类错误，next 给出
   `ssh -N -L <port>:127.0.0.1:<port> <host>` 或升级命令。不做离线排队。
7. **连接配置只在本机**：`popsicle team connect <url> [--token <t>]` 写 `<state_dir>/team.json`（url）与 `$POPSICLE_HOME/team-tokens.json`
   （按 url 存令牌，0600）；`POPSICLE_TEAM_TOKEN` 优先。`team status` 显示服务端版本、延迟、同步状态；`team disconnect` 删除 `team.json`。
   connect 时若本机已有状态库且服务端没有该 workspace，报错并提示先在服务端导入；若服务端已有，本机状态库改名为
   `state.db.before-team` 不再使用。服务端没有该 workspace 且本机为空时创建。
8. **身份**：令牌属于人；请求带 `Popsicle-Session`（已有）与 `Popsicle-Host`（主机名），服务端记审计日志。
9. **本地 daemon**：团队模式下 `popsicle serve` / `popsicle ui` 照常工作，读写走远程后端，变更通知轮询服务端 `data_version`。
10. **分界**：公开仓库提供存储 trait、远程客户端、操作执行函数、`api-spec/store.yaml` 与存储合约测试（可指向任意实现，
    公开 CI 用测试内的最小宿主跑）；`popsicle-team` 提供生产服务端：多 workspace、令牌管理、事务宿主与租约、文件存储、审计、
    导入、备份、systemd 部署。

## Alternatives

| 方案 | 否决理由 |
|---|---|
| 服务端执行整条命令（沿用 `--server`） | 门禁要在有代码的机器上跑；Mac 改的代码得先推送服务端才能跑门禁，阶段文档也只能经接口编辑 |
| 同步整个 `state.db` 文件（rsync / 网盘） | 两台机器并发写会互相覆盖，编号会撞 |
| PostgreSQL | 要重写约 1100 行 SQL 并长期维护两套表结构；两台机器的并发量 SQLite 足够 |
| 阶段文档进 git | 违反 PDR-008「过程状态不进仓库」，且要求每次写文档都提交 |

## Intent Impact

| Intent | 修改 | ADR |
|---|---|---|
| `CollabI14RemoteWriteIsAtomic` | 新增 | ADR-042 D3 |
| `CollabI15CrossMachineNumbersDistinct` | 新增 | ADR-042 D2 |
| `CollabI16TeamUnreachableFailsClosed` | 新增 | ADR-042 D6 |
| `CollabI17SchemaVersionMustMatch` | 新增 | ADR-042 D4 |
| `CollabI18SyncNeverOverwritesUnsyncedEdits` | 新增 | ADR-042 D5 |
| `CollabI11CiEvidenceMatchesHeadSha` | 删除 | ADR-042 D7 |
