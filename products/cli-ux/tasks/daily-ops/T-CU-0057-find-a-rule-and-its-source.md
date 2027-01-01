---
task_id: T-CU-0057
slug: find-a-rule-and-its-source
title: "我按关键字找到规则，并读到它的来源"
journey_stage: daily-ops
audience: ["maintainer", "ai-coding-agent"]
task_type: 操作指南
decision_ref: PDR-031
last_updated: 2027-01-01
last_verified: 2027-01-01
intent_kind: operate
involved_features: ["popsicle"]
prerequisites:
  - "已安装 intent"
limits:
  - "只搜当前检出里的规格，不搜历史版本"
related_intents:
  - "cli-ux/map#FindInSpecs"
  - "cli-ux/map#OpenSource"
related_next_tasks:
  - T-CU-0043
fact_cite:
  - "products/cli-ux/decisions/pdr/PDR-031-machines-specs-and-project-pages.md"
---

# 我按关键字找到规则，并读到它的来源

## 本 task 可解答

- "哪条规则管这件事？"
- "这条规则是谁、为什么定的？"
- "这个产品做过哪些决策？"
- "搜到的是全部吗？"

## 完成路径

1. 按 ⌘K 或在产品页的搜索框里输入关键字，结果分规则、承诺、任务、决策。
2. 打开一条规则，看子句与证据；点来源编号读那条决策。
3. 在产品页的“决策”里浏览这个产品的全部决策记录。

## 可观察的成功标志

- 名字、说明、子句或来源里有这个词的规则都能搜到；没显示完时写明还有多少。
- 一个编号对应多份记录时全部列出；找不到时说找不到。
- 源码打开时停在那条规则上。

## Related Next Tasks

- **T-CU-0043 - 看出产品承诺了什么、哪些验过**

Decision-Ref: PDR-031
