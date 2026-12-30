---
task_id: T-CU-0052
slug: see-where-the-time-goes
title: "我看时间花在哪、多少是白跑"
journey_stage: admin
audience: ["maintainer", "ai-coding-agent"]
task_type: 操作指南
decision_ref: PDR-027
last_updated: 2026-12-31
last_verified: 2026-12-31
intent_kind: operate
involved_features: ["popsicle"]
prerequisites:
  - "项目已 popsicle init"
limits:
  - "只统计已有记录，团队模式下包含同步过来的其他机器的 run"
related_intents:
  - "cli-ux/metrics#TallyChecks"
  - "cli-ux/metrics#RateFirstPass"
  - "cli-ux/metrics#ClassifyRetry"
related_next_tasks:
  - T-CU-0004
fact_cite:
  - "products/cli-ux/decisions/pdr/PDR-027-engineering-metrics.md"
---

# 我看时间花在哪、多少是白跑

## 本 task 可解答

- "检查一共跑了多久？"
- "有多少次其实不用跑？"
- "第一次就过的有多少？"
- "哪些合并了却没收尾？"

## 完成路径

1. `popsicle metrics --days 30`，或打开网页“度量”。
2. 先看重复执行与先失败后通过，再看用时最多的 issue。
3. 重复多的检查考虑打开 `reuse`；不稳定的检查先修环境。

## 可观察的成功标志

- 每个比率都有分母。
- 没有数据的写没有数据。
- 看不出来的（如命令自己在里面排队）写明。

## Related Next Tasks

- **T-CU-0004 - 查询 pipeline 状态并推进 stage**

Decision-Ref: PDR-027
