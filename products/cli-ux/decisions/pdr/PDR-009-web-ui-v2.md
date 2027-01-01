# PDR-009 · 网页 UI 第二版：混合式信息架构、本机 workspace 自动发现、待办与审批

> **Status**: Accepted
> **Date**: 2026-12-02
> **Product**: cli-ux
> **Source-Issue**: PROJ-116（feature-arch-spec run 01M8SKG1SJ09TQQQ64Y12YFFB8）
> **Partially-Superseded-By**: PDR-031（Decision 1 的首页、Runs、Issues 布局）
> **Partially-Supersedes**: PDR-004（导出 Markdown 简报）、PDR-006（Settings 编辑工程画像）、PDR-007（工作流帮助页）、PDR-003（UI 项目打开方式）

## Context

0.9 的网页 UI 只是把 Tauri 时代的页面换了传输层。用户评审（2026-12-02）：达不到产品级；切换项目要输入绝对路径；
多处功能没人用。产品本身已经从「单人单会话」变成「多 agent 并行」，UI 的主线应当是：哪些 agent 在做什么、哪些事在等我。

## Decision

1. **混合式信息架构**：首页是 agent 控制台（「待我处理」+ 各会话实时动态）；Runs 是阶段时间线；Issues 是紧凑列表加侧边预览；
   规约（tasks / intents / 决策）单独一块；⌘K 命令面板贯穿导航与操作。
2. **人在网页里做监控与审批**：看进度、审批需要人确认的阶段、创建 issue；写文档与代码仍由 agent 完成。网页审批与 CLI
   `--confirm` 是同一条命令，门禁照常执行，他人有效认领中的阶段不能审批。
3. **本机 workspace 自动发现**：切换器列出 `$POPSICLE_HOME/workspaces/*/` 的全部 workspace 及其 checkout / worktree；
   失效路径标出并可清理；不再要求输入绝对路径。
4. **去掉**：工作流帮助页、Issues 导出 Markdown、按 Task 分组视图、设置里编辑 PROJECT_CONTEXT。对应 task T-CU-0014、
   T-CU-0017 删除，T-CU-0016 只保留 weekly 巡检与 agent 上下文注入。

## Intent Mapping

| 行 | intent | task |
|---|---|---|
| 1 | `WorkspaceSwitcherListsLocalWorkspaces` | T-CU-0010 |
| 2 | `InboxListsActionableItems` | T-CU-0023 |
| 3 | `WebApprovalGoesThroughStageComplete` | T-CU-0023 |
| — | 删除 `IssueExportMarkdownBrief`、`ProjectContextEditableInSettings`、`WorkflowHelpCenterBrowsable` | T-CU-0014、T-CU-0016、T-CU-0017 |

## Consequences

- cli-ux intent 数不变（删 3 增 3），strict 0 诊断。
- 技术形态见 ADR-041；交付另开 feature-delivery。

## Approval

- **Status**: Accepted
- **Approved by**: 用户（2026-12-02 对话中选定方向与删减项）
- **Approval date**: 2026-12-02
