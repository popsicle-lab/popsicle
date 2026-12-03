# ADR-040 · HTTP API v1 合约：一个分发入口、令牌与 Origin/Host、事件流、一致性测试

> **Status**: Accepted
> **Partially-Superseded-By**: ADR-042（Decision 10「不提供团队端点」：团队模式改用存储 API）
> **Date**: 2026-12-01
> **Product**: cli-ux
> **Source-Issue**: PROJ-106（feature-arch-spec run 01M8S99T8HMGZW4GGXCGMKEGE9）
> **Related RFC**: RFC-0002
> **Refines**: ADR-038（Decision 1–7 的合约细节）
> **Related**: PDR-008 · D3、D8 · 不变量 CollabI6、CollabI7、CollabI12、CollabI13 · T-CU-0022
> **交付 Issue**: 计划 Issue 8 交付（feature-delivery）；网页 UI 在 Issue 9

## Context

ADR-038 决定用一套 HTTP API 替代 Tauri IPC，并要求本地 daemon 校验令牌与 `Origin`/`Host`。本 ADR 定下合约：
端点与命令的对应、令牌交付、校验规则、多项目、错误码、事件推送、`--server` 客户端模式与一致性测试（RFC-0002）。

## Decision

1. **一个分发入口**：HTTP 处理函数把请求解析为 `Command`，调用 CLI 同一个 `run_command`；响应体就是 CLI
   `--format json` 的对象。不另写业务逻辑（CollabI13）。
2. **daemon**：`popsicle serve [--port <p>]` 只绑定 `127.0.0.1`，不提供改绑定地址的选项（CollabI12）；一台机器一个
   daemon（`$POPSICLE_HOME/daemon.json`：`url`、`token`、`pid`、`started_at`，权限 0600），服务所有已注册项目。
3. **校验（路由前，CollabI6）**：`Authorization: Bearer <token>`，WebSocket 用 `?token=`；`Host` ∈
   {`127.0.0.1:<port>`, `localhost:<port>`}；带 `Origin` 时 ∈ {`http://127.0.0.1:<port>`, `http://localhost:<port>`}。
   令牌缺失或错误 → 401，`Host`/`Origin` 不合规 → 403，不触碰状态。令牌每次启动重新生成（32 字节随机数）。
4. **`popsicle ui`**：复用存活的 daemon 或启动一个，用 `http://127.0.0.1:<port>/#token=<token>` 打开浏览器；
   前端把令牌移入 `sessionStorage` 并清除地址栏片段。
5. **项目选择**：请求头 `Popsicle-Project`（路径或注册名），缺省为 daemon 启动时解析到的项目。
6. **错误**：CLI 错误 JSON（`status`、`message`、`next`、`category`）；`invalid-args`→400、`not-found`→404、
   `active-run`/`claimed`/`scope-conflict`/`rebase-required`→409、`gate`→422、其余→500。
7. **事件**：`/v1/ws` 在 `PRAGMA data_version` 变化时推 `{"type":"changed"}`（包括 CLI 直连写入）；前端重取数据。
8. **`api-spec` crate**：`openapi.yaml` + 黑盒一致性测试；默认自起 daemon，`POPSICLE_API_URL`/`POPSICLE_API_TOKEN`
   指向任意实现。测试对每个写操作同时经 API 与 CLI 执行并比较 `issue list`、`pipeline status`。
9. **`--server <url>`**：全局标志，CLI 把解析出的命令发给该 URL；令牌取 `POPSICLE_TOKEN`，其次本机 `daemon.json`。
10. **端点集** = RFC-0002 端点表；`pick_project_directory`、`get_initial_dir` 由浏览器端处理；不提供团队与 P5 端点。

## File Manifest

| Path | Change |
|---|---|
| `crates/api-spec/` | 新 crate：`openapi.yaml` + 一致性测试 |
| `crates/cli-ux/src/serve/` | daemon、认证中间件、路由、事件推送 |
| `crates/cli-ux/src/lib.rs`、`main.rs` | `serve`、`ui`、全局 `--server` |
| `products/cli-ux/intents/collaboration.intent` | `CollabI12DaemonListensOnLoopbackOnly`、`CollabI13ApiMatchesCli` |
| `products/cli-ux/tasks/daily-ops/T-CU-0022-local-http-api.md` | 新 task |

## Consequences

- API 与 CLI 的行为差异只能来自序列化层；一致性测试覆盖它。
- 网页 UI（Issue 9）的每个页面都有对应端点，只换传输层。
- 令牌不落在 Cookie 中，跨站请求无法自动带上凭据。

## Approval

- **Status**: Accepted
- **Approved by**: PROJ-106 feature-arch-spec run 01M8S99T8HMGZW4GGXCGMKEGE9 adr stage（用户授权代批）
- **Approval date**: 2026-12-01
