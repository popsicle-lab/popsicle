---
task_id: T-CU-0023
slug: web-inbox-approve
title: "我在网页首页处理需要我的事项"
journey_stage: daily-ops
audience: ["maintainer"]
task_type: 操作指南
decision_ref: PDR-009
last_updated: 2026-12-02
last_verified: 2026-12-02
intent_kind: produce
involved_features: ["ui", "inbox", "approval", "activity"]
prerequisites:
  - "popsicle ui 已打开"
limits:
  - "网页只做监控与审批；写阶段文档、改代码仍由 agent 完成"
related_intents:
  - "cli-ux/acceptance#InboxListsActionableItems"
  - "cli-ux/acceptance#WebApprovalGoesThroughStageComplete"
  - "cli-ux/collaboration#CollabI4StageCompleteRespectsClaim"
related_next_tasks:
  - T-CU-0010
  - T-CU-0022
fact_cite:
  - "products/cli-ux/decisions/pdr/PDR-009-web-ui-v2.md"
  - "products/cli-ux/decisions/adr/ADR-041-web-ui-v2.md"
---

# 我在网页首页处理需要我的事项

## 本 task 可解答

- "有哪些事在等我处理？"
- "哪个阶段等我审批？在网页审批和 CLI --confirm 一样吗？"
- "哪个 run 门禁没过、需要 rebase，或者认领过期没人管？"

## 前提与限制

首页上半部分是「待我处理」，下半部分是各会话的实时动态。审批走的是与 `pipeline stage complete --confirm` 相同的命令，
门禁照常执行；别的会话持有未过期认领的阶段不能审批（agent 写完文档后应 `pipeline release`）。

## 完成路径

1. 打开首页：「待我处理」按类型列出——
   - **待审批**：当前阶段需要人确认、文档已通过 `doc check`、没有有效认领；
   - **门禁失败**：当前阶段最近一次门禁检查退出码非 0，附命令与证据；
   - **需要 rebase**：晋升阶段报告 `rebase_required`；
   - **认领过期**：会话租约已过期但阶段未完成。
2. 点「审批」：确认对话框显示阶段、文档与门禁；确认后执行 `stage complete --confirm`，结果（包括门禁失败）直接显示。
3. 其他类型点开进入 run 时间线查看证据，按提示在 CLI / agent 里处理。
4. 下半部分的动态流随 `/v1/ws` 实时更新：阶段完成、认领、进度记录。

## 可观察的成功标志

- 每一类事项出现在「待我处理」，处理完后自动消失。
- 网页审批后 `pipeline status` 显示该阶段 completed，证据文件记录门禁结果。
- 对他人认领中的阶段，「审批」不可用并显示认领者与到期时间。

形式化定义：[`acceptance.intent#InboxListsActionableItems`](../../intents/acceptance.intent)、[`acceptance.intent#WebApprovalGoesThroughStageComplete`](../../intents/acceptance.intent)。

## Related Next Tasks

- **[T-CU-0010 - 在网页里切换 workspace](../onboarding/T-CU-0010-ui-open-project-recents.md)**
- **[T-CU-0022 - 本地 HTTP API](T-CU-0022-local-http-api.md)**

## Charter Compliance

- [x] frontmatter 必填字段齐全
- [x] 文件长度 ≤ 150 行
- [x] title 是完整第一人称句子
- [x] 「本 task 可解答」3 个用户原话问句
- [x] Related Next Tasks ≥ 1
