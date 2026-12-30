---
task_id: T-CU-0045
slug: find-what-broke-the-mainline
title: "我看出主干什么时候变坏、是哪次合并"
journey_stage: troubleshooting
audience: ["maintainer", "ai-coding-agent"]
task_type: 操作指南
decision_ref: PDR-025
last_updated: 2026-12-31
last_verified: 2026-12-31
intent_kind: operate
involved_features: ["popsicle"]
prerequisites:
  - "已安装 gh 并登录"
limits:
  - "只支持 GitHub，用 gh 的登录"
related_intents:
  - "cli-ux/external#BlameMerge"
related_next_tasks:
  - T-CU-0004
fact_cite:
  - "products/cli-ux/decisions/pdr/PDR-025-mainline-external-evidence-and-delegation.md"
---

# 我看出主干什么时候变坏、是哪次合并

## 本 task 可解答

- "主干现在是绿的吗？"
- "从哪个提交开始红的？"
- "是哪次合并弄坏的？"

## 完成路径

1. 运行 `popsicle mainline`，或打开网页的“主干”。
2. 看每项检查的最后通过与首次失败。
3. 区间里只有一次合并时看归因；不止一次时，逐个在本地重验或补跑 CI。

## 可观察的成功标志

- 取消与没有结果的检查不算失败。
- 区间里有多次合并时写明说不清。
- 问不到 GitHub 时写明原因。

## Related Next Tasks

- **T-CU-0004 - 查询 pipeline 状态并推进 stage**

Decision-Ref: PDR-025
