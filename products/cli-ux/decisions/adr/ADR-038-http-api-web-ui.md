# ADR-038 · HTTP API v1、本地 daemon 与 Web UI（删除 Tauri）

> **Status**: Accepted
> **Date**: 2026-12-01
> **Product**: cli-ux
> **Source-Issue**: PROJ-97（feature-arch-spec run 00000061）
> **Related RFC**: RFC-0001
> **Supersedes**: ADR-015（Tauri UI 桥）
> **Refined-By**: ADR-040（API v1 合约细节）
> **Related**: PDR-008 · D3、D4（改为删除 Tauri）、D8、D18、C2 · 设计文档 §3.4、§5.2/5.3、§6 · 不变量 I6、I7
> **交付 Issue**: §10-6「HTTP API、本地 daemon、一致性测试」（feature-arch-spec → feature-delivery）、§10-7「Web UI、删除 Tauri」（feature-delivery）

## Context

Tauri 桌面端有 47 个 IPC 命令、含写操作（`create_issue`、`start_issue`、
`complete_stage`、`save_project_config_cmd` 等，§3.4），前端 `ui/src` 约 8700 行
TypeScript 经 `invoke` 直连 `WorkspaceDomain`。双通道（IPC + 未来 HTTP）维护成本高；
团队版需要同一套 API 的服务端实现（D3）。裁决 D18/C2：删除 Tauri，改为网页。

## Decision

1. **一套 HTTP API（OpenAPI v1）两种实现**（D3）：个人版本地 daemon、团队服务端（私有，ADR-039）。新 crate **`api-spec`**：OpenAPI 文档 + 可指向任意实现的 HTTP 黑盒一致性测试。
2. **`popsicle serve`**：本地 daemon。**安全（必须，I6）**：只监听 `127.0.0.1`；启动时生成随机令牌，请求必须携带；校验 `Origin` 与 `Host`（防 CSRF 与 DNS rebinding）。
3. **`popsicle ui`** = 启动 daemon + 打开浏览器；`popsicle ui`（Tauri）删除。
4. **CLI 双模**：保留直连模式（不经 daemon 直接读写共享库）；`--server <url>` 客户端模式（D8）。单二进制。
5. **端点集** = 设计文档 §6 表 + §3.4 的 47 个 IPC 命令中**非 agent-runtime** 部分；`pick_project_directory`、`get_initial_dir` 等文件对话框类由浏览器端处理；agent-runtime 相关命令（`dispatch_issue_remote`、`daemon_*`、`cursor_agent_*`、`agent_runtime_*`、`get_remote_run_mirror`）**不做 HTTP 替代**，随删除。
6. **`GET /v1/capabilities`** → `{edition, api_version, features}`：UI 按 `features` 显示页面；团队专属页面代码放公开仓库按 capabilities 隐藏，计费与管理后台在私有仓库（§9-6 裁决）。
7. **错误模型**沿用 CLI JSON：`status` / `message` / `next`。
8. **删除**：`crates/cli-ux/src/ui`、`ui` Cargo feature、Tauri 依赖、DMG 桌面应用——DMG 只分发 CLI。
9. 新增 UI 页面：活跃会话（run 的 worktree、认领会话、最后心跳、过期租约）与观测数据（按会话/run/技能统计）。
10. delivery pipeline 不得修改 `products/**/*.intent`（I7，现有不变量，本 API 不例外）。

## File Manifest

| Path | Change |
|---|---|
| `crates/api-spec/` | 新 crate：OpenAPI v1 + 一致性测试 |
| `crates/cli-ux/src/` | `serve` / `ui`（daemon+浏览器）/ `--server` 客户端模式 |
| `ui/src/` | `invoke` → HTTP + WebSocket 客户端 |
| `crates/cli-ux/src/ui/`、`ui` feature、Tauri 依赖、DMG 桌面应用 | 删除 |
| `products/cli-ux/intents/collaboration.intent` | `CollabI6`、`CollabI7` |

## Consequences

- 前端界面基本不重写，只换传输层；47 个命令在 P3 完成前逐项对账。
- `capabilities` 是 UI 唯一版本探测面；个人版页面不显示团队功能。

## Approval

- **Status**: Accepted
- **Approved by**: PROJ-97 feature-arch-spec run 00000061 adr stage
- **Approval date**: 2026-12-01
