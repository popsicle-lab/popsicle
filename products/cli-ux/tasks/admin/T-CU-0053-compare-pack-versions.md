---
task_id: T-CU-0053
slug: compare-pack-versions
title: "我看换了技能包版本之后有没有变化"
journey_stage: admin
audience: ["maintainer", "ai-coding-agent"]
task_type: 操作指南
decision_ref: PDR-027
last_updated: 2027-01-01
last_verified: 2026-12-31
intent_kind: operate
involved_features: ["popsicle"]
prerequisites:
  - "项目已 popsicle init"
limits:
  - "这不是对照实验"
related_intents:
  - "cli-ux/metrics#GroupRunsByPack"
  - "cli-ux/metrics#ComparePacks"
related_next_tasks:
  - T-CU-0004
fact_cite:
  - "products/cli-ux/decisions/pdr/PDR-027-engineering-metrics.md"
  - "products/cli-ux/decisions/pdr/PDR-035-compare-packs-by-content.md"
---

# 我看换了技能包版本之后有没有变化

## 本 task 可解答

- "升级之后返工少了吗？"
- "是变快了，还是只是任务简单？"
- "版本号没变，内容改了，看得出来吗？"

## 完成路径

1. `popsicle metrics packs`。
2. 先看质量，再看时间。
3. 样本不够时等更多的 run。

## 可观察的成功标志

- 只比同一条流水线、同一类 issue。
- 少于 5 个 run 不给差值，写明两边各有几个。
- 版本号相同而内容不同的分成两组，带摘要。
- 仓库里的内容与历史未知各自单列，不参与对照。
- popsicle 不说哪个更好。

## Related Next Tasks

- **T-CU-0004 - 查询 pipeline 状态并推进 stage**

Decision-Ref: PDR-027、PDR-035
