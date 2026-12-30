---
task_id: T-CU-0039
slug: see-coverage-change
title: "我看出这次改动让哪些规则不再被验证"
journey_stage: daily-ops
audience: ["maintainer", "ai-coding-agent"]
task_type: 操作指南
decision_ref: PDR-022
last_updated: 2026-12-31
last_verified: 2026-12-31
intent_kind: operate
involved_features: ["popsicle"]
prerequisites:
  - "项目绑定了 accept"
limits:
  - "只和当前提交的祖先比较"
related_intents:
  - "cli-ux/quality#ReportCoverageChange"
  - "cli-ux/quality#AcceptCoverage"
related_next_tasks:
  - T-CU-0004
fact_cite:
  - "products/cli-ux/decisions/pdr/PDR-022-red-green-and-coverage-change.md"
---

# 我看出这次改动让哪些规则不再被验证

## 本 task 可解答

- "这次改动有没有让原来验过的规则不再被验证？"
- "新加的规则里哪些还没证明？"
- "删掉绑定会不会让结果看起来更好？"
- "怎么让变差时直接拦下来？"

## 完成路径

1. 照常完成带 `accept` 检查的阶段。
2. `popsicle pipeline status --run <run> --format json` 的 `checks[].coverage` 给出基线、分母、不再成立的、新增未证明的与没有验到的需求文件。
3. 要在变差时拦下，给检查写 `coverage: no-loss`。

## 可观察的成功标志

- 删除绑定后，对应子句列为不再成立。
- 没有基线时写明没有，不显示为零。
- 没有验到的需求文件列出上次验过的提交。

## Related Next Tasks

- **T-CU-0004 - 查询 pipeline 状态并推进 stage**

Decision-Ref: PDR-022
