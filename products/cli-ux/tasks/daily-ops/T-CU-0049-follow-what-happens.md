---
task_id: T-CU-0049
slug: follow-what-happens
title: "我的工具接着发生的事往下做"
journey_stage: daily-ops
audience: ["maintainer", "ai-coding-agent"]
task_type: 操作指南
decision_ref: PDR-026
last_updated: 2026-12-31
last_verified: 2026-12-31
intent_kind: operate
involved_features: ["popsicle"]
prerequisites:
  - "项目已 popsicle init"
limits:
  - "序号只在本机有效"
related_intents:
  - "cli-ux/coordination#ReportEvent"
related_next_tasks:
  - T-CU-0004
fact_cite:
  - "products/cli-ux/decisions/pdr/PDR-026-decisions-events-wrapup-and-traces.md"
---

# 我的工具接着发生的事往下做

## 本 task 可解答

- "检查跑完了怎么知道？"
- "哪个 issue 刚变得能做？"
- "断开过，会不会漏掉？"

## 完成路径

1. `popsicle events --format json`，记下最后的序号。
2. 下次 `popsicle events --since <序号> --wait 60`。
3. 按 `kind` 决定做什么；命令在事件里。

## 可观察的成功标志

- 同一件事只出现一次。
- 断开后从上次的序号续读，不漏。
- popsicle 不启动任何会话。

## Related Next Tasks

- **T-CU-0004 - 查询 pipeline 状态并推进 stage**

Decision-Ref: PDR-026
