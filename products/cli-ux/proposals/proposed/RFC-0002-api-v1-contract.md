---
artifact: rfc
rfc_id: RFC-0002
slug: api-v1-contract
title: "HTTP API v1 合约：端点、令牌、Origin/Host 校验、事件流与一致性测试"
target_product: cli-ux
status: Proposed
generated_by: rfc-writer
date: 2026-12-01
source_artifact: "artifacts/01M8S99T8HMGZW4GGXCGMKEGE9/（PROJ-106 rfc 阶段）"
realized_by_adr: [ADR-040]
related_adrs: [ADR-038, ADR-035, ADR-036, ADR-037]
related_prd: "PROJ-106 prd 阶段文档"
quality_score: 90
---

# RFC-0002 · HTTP API v1 合约

## Context

ADR-038 定下方向：一套 HTTP API（OpenAPI v1）两种实现，本地 daemon `popsicle serve`、`popsicle ui` 打开浏览器、
CLI 直连与 `--server` 双模、删除 Tauri。它没有定下：端点与命令的逐条对应、令牌怎么交给浏览器、`Origin`/`Host`
的精确规则、多项目怎么选、错误码映射、事件推送的内容、一致性测试怎么指向任意实现。桌面端现有 38 个与工作区相关的
IPC 命令（`crates/cli-ux/src/ui/commands.rs`），网页 UI（Issue 9）只换传输层，所以每个命令都要有去处。

## Goals

- 每个 CLI 命令与每个保留的 IPC 命令都有一个 HTTP 端点；响应字段与 CLI `--format json` 相同。
- 本地 daemon 不能被其它网页或局域网调用（CollabI6、CollabI12）。
- 同一操作经 API 与经 CLI 直连得到相同状态（CollabI13）；团队服务端用同一套一致性测试证明。

**Non-Goals**：团队端点（`/v1/members`、`/v1/inbox`、`/v1/reviews`、`/v1/promotions`、`/v1/evidence`）；P5 端点
（`/v1/reservations`、`/v1/runs/{id}/claims` 影响范围、`context-marks`）；agent-runtime 远程派发；HTTPS（只监听回环）。

**NFR**：本机单请求 p95 < 50 ms（不含门禁命令）；daemon 空闲 RSS < 30 MB；令牌 32 字节随机数。

## Proposed Design

```mermaid
flowchart LR
  B["浏览器 ui/"] -- "Bearer 令牌 + Origin" --> D["popsicle serve 127.0.0.1"]
  C["popsicle --server"] -- "Bearer 令牌" --> D
  D --> R["请求 → Command"]
  R --> W["run_command(WorkspaceDomain)"]
  L["popsicle 直连"] --> W
  W --> S[("state.db")]
  D -- "/v1/ws 变更事件" --> B
  T["api-spec 一致性测试"] -- "HTTP" --> D
```

1. **一个分发入口**：HTTP 处理函数把请求解析成 `Command`，调用与 CLI 相同的 `run_command`，把 `CommandResponse`
   按 CLI JSON 的形状序列化。API 与 CLI 不可能各自实现一遍业务（CollabI13 的实现手段）。
2. **daemon 与令牌**：`popsicle serve [--port <p>]`（默认随机端口）只绑定 `127.0.0.1`；启动生成 32 字节随机令牌，
   写 `$POPSICLE_HOME/daemon.json`（`url`、`token`、`pid`、`started_at`，权限 0600）；一台机器一个 daemon，服务所有已注册项目。
   `popsicle ui` 读到存活的 daemon 就复用，否则启动，然后打开 `http://127.0.0.1:<port>/#token=<token>`；
   前端把令牌从 URL 片段（不发往服务器）移入 `sessionStorage`。
3. **校验（每个请求，CollabI6）**：`Authorization: Bearer <token>`（WebSocket 用 `?token=`，浏览器不能给 WS 设头）；
   `Host` 必须是 `127.0.0.1:<port>` 或 `localhost:<port>`；若带 `Origin`，必须是 `http://127.0.0.1:<port>` 或
   `http://localhost:<port>`。缺令牌或令牌错 → 401；`Host`/`Origin` 不合规 → 403；均在路由前拒绝，不触碰状态。
4. **选项目**：请求头 `Popsicle-Project: <路径或注册名>`，缺省为 daemon 启动时解析到的项目；与 CLI 的 `--project` 同义。
5. **错误映射**：沿用 CLI 错误 JSON（`status`、`message`、`next`、`category`）；`invalid-args`→400、`not-found`→404、
   `active-run`/`claimed`/`scope-conflict`/`rebase-required`→409、`gate`→422、其余→500。
6. **事件推送 `/v1/ws`**：daemon 每 500 ms 读 `PRAGMA data_version`（任何连接写库都会变，包括 CLI 直连），变化时推
   `{"type":"changed"}`；前端收到后重取当前页面数据。不推送行级差异，避免两份状态模型。
7. **`--server <url>` 客户端模式**：CLI 解析出 `Command` 后改为发 HTTP 请求，打印响应；令牌取 `POPSICLE_TOKEN`，
   其次本机 `daemon.json`。
8. **`api-spec` crate**：`openapi.yaml`（v1 合约，CI 校验与路由表一致）+ 黑盒一致性测试：
   默认自己起一个临时 daemon；设置 `POPSICLE_API_URL`、`POPSICLE_API_TOKEN` 则指向任意实现（团队服务端复用）。

**端点表**（个人版 v1；`{p}` 由 `Popsicle-Project` 选择）：

| 方法 | 路径 | 对应 CLI / IPC |
|---|---|---|
| GET | `/v1/capabilities` | `{edition, api_version, features}` |
| GET | `/v1/doctor` | `doctor`；IPC `get_workspace_info` |
| GET/POST/DELETE | `/v1/projects`、`/v1/projects/{name}` | `project list/add/remove`；IPC 项目注册类 6 个 |
| POST | `/v1/projects/default` | `project use` |
| GET/POST | `/v1/issues` | `issue list` / `issue create` |
| GET | `/v1/issues/{key}` | `issue show`；IPC `get_issue`、`get_issue_guidance` |
| POST | `/v1/issues/{key}/start` | `issue start`（body：`pipeline`、`worktree`、`path`） |
| POST | `/v1/issues/{key}/close` | `issue close`（body：`no_run`） |
| POST | `/v1/issues/{key}/tasks` | `issue link` |
| GET | `/v1/issue-form` | IPC `get_create_issue_form_options` |
| GET | `/v1/runs/{id}` | `pipeline status` |
| GET | `/v1/runs/{id}/next` | `pipeline next` |
| POST/DELETE | `/v1/runs/{id}/stages/{s}/claim` | `pipeline claim` / `pipeline release` |
| POST | `/v1/runs/{id}/stages/{s}/complete` | `pipeline stage complete`（body：`confirm`） |
| GET/POST | `/v1/runs/{id}/notes` | `run note` |
| GET | `/v1/runs/{id}/docs` | `doc list --run` |
| POST | `/v1/docs` | `doc create` |
| GET | `/v1/docs/{id}`、`/v1/docs/{id}/content` | `doc show`；IPC `read_doc` |
| POST | `/v1/docs/{id}/check` | `doc check` |
| GET/POST | `/v1/sessions`、`DELETE /v1/sessions/{id}` | `session list/start/end` |
| POST | `/v1/sessions/{id}/heartbeat` | 带会话命令的心跳 |
| GET | `/v1/activity?run=&issue=` | 活动流（`activity` 表） |
| GET | `/v1/products`、`/v1/products/{id}/health` | IPC `list_product_names`、`get_product_health` |
| POST | `/v1/products/{id}/pin` | `product pin` |
| GET/PUT | `/v1/project/config`、`/v1/project/context` | IPC 项目配置与 PROJECT_CONTEXT 读写 4 个 |
| GET | `/v1/context?product=` | `context` |
| GET | `/v1/graph/tasks`、`/v1/graph/intents`（`?format=mermaid`） | IPC `scan_*`、`*_mermaid` 5 个 |
| GET | `/v1/files/task`、`/v1/files/intent`、`/v1/intent-ref` | IPC `read_task_content`、`read_intent_file_cmd`、`resolve_intent_ref_cmd` |
| GET | `/v1/workflows` | IPC `get_workflow_catalog` |
| POST/GET | `/v1/telemetry/events`、`/v1/telemetry/runs/{id}` | `tool run telemetry action=record/report`；IPC `get_telemetry_run_detail` |
| POST | `/v1/tools/{tool}` | `tool run`（intent-validate、mermaid-diagram） |
| WS | `/v1/ws` | 变更事件 |

浏览器端处理（无端点）：`pick_project_directory`、`get_initial_dir`（改为输入路径或从注册列表选）。
Issue 9 删除：`get_active_project`、`set_project_dir`、`resolve_startup_project`（由 `Popsicle-Project` 头与 `GET /v1/projects` 替代）。

## Alternatives

- **令牌放 Cookie**：同源浏览器请求自动携带，跨站请求也会携带（CSRF 面）；Bearer 头不会被跨站自动发出。不采纳。
- **每个项目一个 daemon**：端口与令牌按项目分散，UI 切项目要换连接。不采纳。
- **行级事件推送**：要第二套变更模型，且 CLI 直连写入无法产生行级事件。不采纳，用 `data_version`。

## Intent & Decision Mapping

| 不变量 | 决策 | 实现手段 |
|---|---|---|
| CollabI6 | ADR-040 Decision 3 | 路由前的令牌、`Host`、`Origin` 中间件 |
| CollabI12 | ADR-040 Decision 2 | 绑定地址固定 `127.0.0.1`，不提供 `--host` |
| CollabI13 | ADR-040 Decision 1、8 | 单一 `run_command` 分发 + 一致性测试同时走 API 与 CLI |
| CollabI7 | ADR-038 Decision 10 | 现有 delivery 边界不变 |

## Risks

- 门禁命令（`make check`）经 `complete` 端点执行，耗时数分钟：HTTP 超时由客户端放宽，daemon 不设请求超时。
- 浏览器扩展可读页面 URL 片段：令牌在载入后立即从地址栏清除；daemon 重启换令牌。

## Rollout

P2（本 RFC）：`serve`、`--server`、`api-spec`、端点表全部；P3（Issue 9）：网页 UI 换传输层、删除 Tauri、发布 0.9.0。

## File Manifest

| Path | Change |
|---|---|
| `crates/api-spec/` | 新 crate：`openapi.yaml` + 一致性测试 |
| `crates/cli-ux/src/serve/` | daemon、认证中间件、路由 → `Command`、事件推送 |
| `crates/cli-ux/src/lib.rs` | `serve`、`ui`（daemon + 浏览器）、全局 `--server` |
| `products/cli-ux/intents/collaboration.intent` | `CollabI12`、`CollabI13` |
| `products/cli-ux/tasks/daily-ops/T-CU-0022-local-http-api.md` | 新 task |

`Decision-Ref: ADR-038`
