---
task_id: T-CU-0061
slug: follow-a-promise-to-its-implementation
title: "我从一个能力看到它的规则、实现和证据"
journey_stage: daily-ops
audience: ["maintainer", "ai-coding-agent"]
task_type: 操作指南
decision_ref: PDR-034
last_updated: 2027-01-01
last_verified: 2027-01-01
intent_kind: operate
involved_features: ["popsicle"]
prerequisites:
  - "已安装 intent"
limits:
  - "实现指验收绑定里的调用入口，不定位到源码行"
related_intents:
  - "cli-ux/map#NameImplementation"
related_next_tasks:
  - T-CU-0060
fact_cite:
  - "products/cli-ux/decisions/pdr/PDR-034-product-map-as-cards.md"
---

# 我从一个能力看到它的规则、实现和证据

## 本 task 可解答

- "这个产品能做什么？"
- "这个承诺靠哪几条规则做到？"
- "这条规则接到哪段实现上？"
- "它在多步操作里会不会出问题？"

## 完成路径

1. 打开网页的“产品”，选一个产品，先看能力卡片。
2. 点承诺看为什么、怎么算做到、靠哪些规则；点规则看子句、例子、实现与证据。
3. 规则旁边有“推演”的入口时，点进去看范围、最短反例与实现上的回放。
4. 要查某一条规则，切到目录或表格，或用搜索。

## 可观察的成功标志

- 能力的次序与产品声明一致；没有承诺的能力、没有归组的承诺与规则都看得到。
- 没有绑定的规则写“还没有接到实现上”。
- 推演与回放单独显示，不把规则变成“成立”。

## Related Next Tasks

- **T-CU-0060 - 分得清现在成立，还是以前验过**

Decision-Ref: PDR-034
