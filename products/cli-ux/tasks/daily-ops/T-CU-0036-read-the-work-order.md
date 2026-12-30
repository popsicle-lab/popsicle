---
task_id: T-CU-0036
slug: read-the-work-order
title: "我照工作单做完当前这一步"
journey_stage: daily-ops
audience: ["maintainer", "ai-coding-agent"]
task_type: 操作指南
decision_ref: PDR-021
last_updated: 2026-12-31
last_verified: 2026-12-31
intent_kind: operate
involved_features: ["popsicle"]
prerequisites:
  - "已有进行中的 run"
limits:
  - "只给当前阶段的指引"
related_intents:
  - "cli-ux/pack#DeliverStep"
related_next_tasks:
  - T-CU-0004
fact_cite:
  - "products/cli-ux/decisions/pdr/PDR-021-packs-and-work-orders.md"
---

# 我照工作单做完当前这一步

## 本 task 可解答

- "这一步要做什么，做到什么算完？"
- "哪些文件我可以改，哪些不能？"
- "指引太长，怎么只看其中一节？"
- "我的环境里没有技能文件，怎么办？"

## 完成路径

1. `popsicle pipeline next --run <run>` 取工作单：目标、上游产物、可改范围、所需产出、检查与指引正文。
2. 正文较长时按 `sections` 里的标题用 `popsicle pipeline read --run <run> --section <标题>` 取。
3. 模板与参考文件用 `popsicle pipeline read --run <run> --doc <文件>` 读。
4. 按 `deliver` 写的步骤交付。

## 可观察的成功标志

- 没有技能文件的环境里，工作单仍含指引正文。
- 工作单写明包名、版本与摘要。

## Related Next Tasks

- **T-CU-0004 - 查询 pipeline 状态并推进 stage**

Decision-Ref: PDR-021
