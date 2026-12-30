---
task_id: T-CU-0047
slug: choose-what-to-merge
title: "我决定先合并哪个 PR"
journey_stage: daily-ops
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
  - "依赖来自 issue 之间登记的先后"
related_intents:
  - "cli-ux/external#SuggestMerge"
related_next_tasks:
  - T-CU-0004
fact_cite:
  - "products/cli-ux/decisions/pdr/PDR-025-mainline-external-evidence-and-delegation.md"
---

# 我决定先合并哪个 PR

## 本 task 可解答

- "哪些 PR 现在能合并？"
- "这个 PR 为什么还不能合？"
- "先合哪个？"

## 完成路径

1. 运行 `popsicle mainline`，看“打开的 PR”。
2. 按给出的顺序在托管服务上合并。
3. 合并一个之后再看一次：基线变了，后面的可能要更新并重验。

## 可观察的成功标志

- 依赖没合并的排在后面，并写明等哪个。
- popsicle 不替你合并，也不更新分支。

## Related Next Tasks

- **T-CU-0004 - 查询 pipeline 状态并推进 stage**

Decision-Ref: PDR-025
