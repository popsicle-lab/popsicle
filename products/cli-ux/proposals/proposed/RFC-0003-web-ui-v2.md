# RFC-0003 · 网页 UI 第二版的技术形态

> **Status**: Accepted（→ ADR-041）
> **Date**: 2026-12-02
> **Product**: cli-ux
> **Source-PDR**: PDR-009

## Problem

PDR-009 定了产品方向，没有定：路由与深链接、待办由谁计算、审批与认领的关系、workspace 发现的数据来源与清理边界、
哪些端点随页面一起删除、前端结构。

## Proposed Design

1. **路由**：前端用 History API 路由（`/`、`/runs`、`/runs/<id>`、`/issues`、`/issues/<key>`、`/specs/<product>/...`、
   `/settings`）；daemon 已对非 `/v1` 路径回落 `index.html`，深链接与刷新无需改后端。不引入路由库，一个 50 行的 hook。
2. **待办在服务端计算**：新增 `GET /v1/views/inbox`，遍历活跃 run 的当前阶段，按 PDR-009 的四类输出条目
   （approval / gate_failed / rebase_required / claim_expired），每条带 run、阶段、原因与证据。规则只在一处，团队服务端实现同一端点即可。
   - approval：阶段 `requires_approval` 且在当前审批模式下需要人确认、阶段技能文档 `doc check` 通过、无有效认领。
   - gate_failed：证据文件中该阶段最近一次检查退出码非 0。
   - rebase_required：晋升阶段且 checkout 不含 pinned commit（与 `pipeline next` 同一判定）。
   - claim_expired：阶段有认领但租约已过。
3. **审批 = `POST /v1/runs/{id}/stages/{stage}/complete {confirm:true}`**，不新增命令；认领冲突返回 409 `claimed:`，前端展示认领者。
   agent 在需要人确认的阶段写完文档后 `pipeline release`，阶段才进入待审批。
4. **workspace 发现**：新增 `GET /v1/views/workspaces`，扫描 `$POPSICLE_HOME/workspaces/*/`：`roots.json` 给出 checkout 与 worktree，
   `global.json` 给出名字与最近打开时间，逐条检查目录是否存在。`POST /v1/workspaces/{id}/prune` 只删 `roots.json` 中目录已不存在的条目
   （与 doctor 同一逻辑），不删状态数据；删除状态目录仍只能用 `project remove --purge`。
5. **动态流**：`GET /v1/activity`（已有）+ `/v1/ws` 变更事件触发增量刷新。
6. **删除的端点**：`PUT /v1/project/context`、`GET /v1/workflows` 及其后端读取函数随页面删除；`GET /v1/project/context` 保留
   （agent 上下文仍读它）。
7. **前端结构**：`ui/src/app/`（外壳、路由、⌘K、workspace 切换器）、`ui/src/pages/`（Home、Runs、RunDetail、Issues、Specs、Settings）、
   `ui/src/components/`（共享）；旧的 Issue 弹窗、马赛克卡片、工作流帮助、导出、retro 横幅删除。

## Alternatives

- 待办在前端拼：要拉全部 run 的证据与 pipeline 定义，规则在两种实现里重复——否。
- 网页审批时自动接管认领：绕过 CollabI4——否。

## Rollout

一个 feature-delivery issue；完成后 0.10.0。
