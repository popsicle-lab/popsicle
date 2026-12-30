---
task_id: T-CU-0037
slug: correct-an-issue
title: "我更正一个 issue 写错的内容"
journey_stage: daily-ops
audience: ["maintainer", "ai-coding-agent"]
task_type: 操作指南
decision_ref: PDR-021
last_updated: 2026-12-31
last_verified: 2026-12-31
intent_kind: operate
involved_features: ["popsicle"]
prerequisites:
  - "项目已 popsicle init"
limits:
  - "不能改类型与产品"
related_intents:
  - "cli-ux/pack#EditIssue"
related_next_tasks:
  - T-CU-0004
fact_cite:
  - "products/cli-ux/decisions/pdr/PDR-021-packs-and-work-orders.md"
---

# 我更正一个 issue 写错的内容

## 本 task 可解答

- "issue 描述写错了，要重建吗？"
- "任务号要不要在描述里再写一遍？"
- "脚本怎么读 issue 列表？"

## 完成路径

1. `popsicle issue edit <KEY> --description "<新描述>"`，也可以改 `--title`、`--priority`、`--scope`。
2. 任务关联用 `popsicle issue link <KEY> --tasks …` 改，描述里不用重复。
3. `popsicle issue list --format json` 的 `issues` 是数组，每项一个对象。

## 可观察的成功标志

- 编号、任务关联与 run 不变。
- 没有写任务号的描述也能启动交付 run。

## Related Next Tasks

- **T-CU-0004 - 查询 pipeline 状态并推进 stage**

Decision-Ref: PDR-021
