---
task_id: T-CU-0050
slug: make-sure-it-is-really-finished
title: "我确认这次交付真的结束了"
journey_stage: daily-ops
audience: ["maintainer", "ai-coding-agent"]
task_type: 操作指南
decision_ref: PDR-026
last_updated: 2027-01-01
last_verified: 2026-12-31
intent_kind: operate
involved_features: ["popsicle"]
prerequisites:
  - "用 PR 交付的项目：已安装 gh 并登录"
limits:
  - "只核对，不合并、不删除"
related_intents:
  - "cli-ux/coordination#CountReview"
  - "cli-ux/coordination#FinishDelivery"
related_next_tasks:
  - T-CU-0004
fact_cite:
  - "products/cli-ux/decisions/pdr/PDR-026-decisions-events-wrapup-and-traces.md"
  - "products/cli-ux/decisions/pdr/PDR-032-delivery-state-and-evidence-that-applies.md"
---

# 我确认这次交付真的结束了

## 本 task 可解答

- "PR 真的合并了吗？"
- "目录里还有没提交的改动吗？"
- "我有没有权限合并？"
- "需要别人复查，什么样的批准才算？"

## 完成路径

1. `popsicle wrapup <KEY 或议题>`。
2. 按“没好”的逐条处理，“不知道”的去问清楚。
3. 议题的“最终提交已合验”没好时，先 `popsicle topic verify <议题>`。
4. 要求独立复查的项目在 `workflow.independent_review: true` 声明；不用 PR 的项目写 `workflow.delivery: push` 或 `local`。

## 可观察的成功标志

- 每条写好、没好或不知道。
- 自己批准自己的 PR 不算。
- 批准之后又有新提交，要重新批准。

## Related Next Tasks

- **T-CU-0004 - 查询 pipeline 状态并推进 stage**

Decision-Ref: PDR-026、PDR-032
