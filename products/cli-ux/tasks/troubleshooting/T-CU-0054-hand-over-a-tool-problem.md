---
task_id: T-CU-0054
slug: hand-over-a-tool-problem
title: "我把工具的问题整理给上游"
journey_stage: troubleshooting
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
  - "认不出业务内容里的秘密"
related_intents:
  - "cli-ux/metrics#PrepareProblem"
related_next_tasks:
  - T-CU-0004
fact_cite:
  - "products/cli-ux/decisions/pdr/PDR-027-engineering-metrics.md"
---

# 我把工具的问题整理给上游

## 本 task 可解答

- "怎么把这次失败给上游看？"
- "日志里有没有不能给别人的东西？"

## 完成路径

1. `popsicle problem <run> --check <检查> --out <目录>`。
2. 自己看一遍材料。
3. 由你决定发给谁。

## 可观察的成功标志

- 令牌、路径、用户名、主机名、邮箱、IP 都已替换。
- 替换后仍有命中时不写出。
- popsicle 不发送。

## Related Next Tasks

- **T-CU-0004 - 查询 pipeline 状态并推进 stage**

Decision-Ref: PDR-027
