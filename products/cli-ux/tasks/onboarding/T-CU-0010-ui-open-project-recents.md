---
task_id: T-CU-0010
slug: ui-open-project-recents
title: "我在网页里切到本机任一 workspace，不用输入路径"
journey_stage: onboarding
audience: ["end-user", "maintainer"]
task_type: 操作指南
decision_ref: PDR-009
last_updated: 2026-12-02
last_verified: 2026-12-02
intent_kind: produce
involved_features: ["ui", "workspace-switcher", "global.json", "roots.json"]
prerequisites:
  - "已安装 popsicle CLI（网页 UI 内嵌于二进制）"
  - "至少一个仓库执行过 popsicle init"
limits:
  - "只列出本机 $POPSICLE_HOME 下的 workspace；团队服务端的项目列表由团队版提供"
related_intents:
  - "cli-ux/acceptance#WorkspaceSwitcherListsLocalWorkspaces"
  - "cli-ux/acceptance#UiProjectOpenPersistsRecents"
related_next_tasks:
  - T-CU-0009
  - T-CU-0023
fact_cite:
  - "products/cli-ux/decisions/pdr/PDR-009-web-ui-v2.md"
  - "products/cli-ux/decisions/adr/ADR-041-web-ui-v2.md"
---

# 我在网页里切到本机任一 workspace，不用输入路径

## 本 task 可解答

- "网页里能看到本机所有 workspace 吗？"
- "切换项目还要输入绝对路径吗？"
- "路径失效的 workspace 会怎样显示？"

## 前提与限制

`popsicle ui` 打开的网页由本机 daemon 提供（ADR-038、ADR-040）。每个 workspace 的状态目录
`$POPSICLE_HOME/workspaces/<workspace_id>/` 里的 `roots.json` 记录了它的 checkout 与 worktree，切换器据此列出。

## 完成路径

1. 执行 `popsicle ui`，浏览器打开。
2. 点侧栏顶部的 workspace 切换器（或 ⌘K 输入项目名）：列出本机全部 workspace，每个 workspace 下列出它的主 checkout 和各个 worktree，最近打开的排在前面。
3. 选中一项即切换；页面数据、实时刷新都换成该 checkout。`global.json` 记录最近打开时间。
4. 目录已不存在的 checkout 显示为失效；点「清理失效路径」从 `roots.json` 中去掉它们（不删状态数据）。

## 可观察的成功标志

- 切换器列出的 workspace 数等于 `$POPSICLE_HOME/workspaces/` 下的目录数。
- 失效路径带「失效」标记且不可选中。
- 切换后 `~/.popsicle/global.json` 中该项目的 `last_opened_at` 更新。

形式化定义：[`acceptance.intent#WorkspaceSwitcherListsLocalWorkspaces`](../../intents/acceptance.intent)、[`acceptance.intent#UiProjectOpenPersistsRecents`](../../intents/acceptance.intent)。

## Related Next Tasks

- **[T-CU-0009 - 在 CLI 里切换已注册项目](../daily-ops/T-CU-0009-switch-registered-projects.md)**
- **[T-CU-0023 - 在网页首页处理需要我的事项](../daily-ops/T-CU-0023-web-inbox-approve.md)**

## Charter Compliance

- [x] frontmatter 必填字段齐全
- [x] 文件长度 ≤ 150 行
- [x] title 是完整第一人称句子
- [x] 「本 task 可解答」3 个用户原话问句
- [x] Related Next Tasks ≥ 1
