# ADR-041 · 网页 UI 第二版：路由、待办、审批、workspace 发现

> **Status**: Accepted
> **Date**: 2026-12-02
> **Product**: cli-ux
> **Source-RFC**: RFC-0003-web-ui-v2.md
> **Source-PDR**: PDR-009
> **Extends**: ADR-038（网页 UI）、ADR-040（API v1）
> **Partially-Supersedes**: ADR-016（项目切换器）、ADR-024（Issue 导出）、ADR-026（Settings 工程画像编辑部分）

## Decision

1. 前端 History API 路由：`/`、`/runs`、`/runs/<id>`、`/issues`、`/issues/<key>`、`/specs/<product>`、`/settings`；无路由库。
2. `GET /v1/views/inbox`：服务端计算四类待办（approval、gate_failed、rebase_required、claim_expired），规则见 RFC-0003 §2。
3. 网页审批调用既有 `POST /v1/runs/{id}/stages/{stage}/complete`（`confirm: true`）；认领冲突照常 409；不提供接管认领。
4. `GET /v1/views/workspaces` 列出本机全部 workspace（`roots.json` + `global.json` + 目录存在性）；
   `POST /v1/workspaces/{id}/prune` 只移除失效的 root 条目。
5. 删除 `PUT /v1/project/context` 与 `GET /v1/workflows` 及前端的工作流帮助、导出 Markdown、按 Task 分组、Issue 弹窗、retro 横幅。
6. 前端分为 `app/`（外壳、路由、⌘K、workspace 切换器）、`pages/`、`components/`。

## Consequences

- `openapi.yaml` 与路由表增删同步，api-spec 一致性测试覆盖新端点。
- intent：`WorkspaceSwitcherListsLocalWorkspaces`、`InboxListsActionableItems`、`WebApprovalGoesThroughStageComplete`。

## Approval

- **Status**: Accepted
- **Approved by**: PROJ-116 feature-arch-spec run（用户授权代批）
- **Approval date**: 2026-12-02
