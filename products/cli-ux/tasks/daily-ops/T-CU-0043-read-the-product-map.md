---
task_id: T-CU-0043
slug: read-the-product-map
title: "我看出产品承诺了什么、哪些验过"
journey_stage: daily-ops
audience: ["maintainer", "ai-coding-agent"]
task_type: 操作指南
decision_ref: PDR-024
last_updated: 2027-01-01
last_verified: 2026-12-31
intent_kind: operate
involved_features: ["popsicle"]
prerequisites:
  - "已安装 intent"
limits:
  - "产品摘要与生命周期需要较新的 intent-lang"
related_intents:
  - "cli-ux/map#ShowClause"
  - "cli-ux/map#SummarizeRules"
  - "cli-ux/map#PlaceRules"
  - "cli-ux/map#ListCapabilities"
related_next_tasks:
  - T-CU-0004
fact_cite:
  - "products/cli-ux/decisions/pdr/PDR-024-product-map-and-pages.md"
---

# 我看出产品承诺了什么、哪些验过

## 本 task 可解答

- "这个产品做什么？"
- "哪些能力有承诺，哪些还没有验过？"
- "这条失败影响哪个能力？"
- "这个结论是当前提交的吗？"
- "什么条件下状态才会转移？"

## 完成路径

1. 打开网页的“产品”，先看到每个产品与它的能力卡片；或运行 `popsicle product map <产品>`。
2. 从能力点到承诺，再到规则、例子与子句的证据。
3. 看证据旁边的 run 与提交；标着“曾经成立”的，重新验收后才算数（T-CU-0060）。
4. 切到“状态”看生命周期与每个转移的条件。

## 可观察的成功标志

- 没有验收过的子句显示“没有证据”，不是通过也不是失败。
- 能力的次序与产品声明一致；没有承诺的能力也列出。
- 没有承诺引用的规则列在“未归类”。
- 缺工具或版本太旧时，页面写明原因与需要的版本。

## Related Next Tasks

- **T-CU-0004 - 查询 pipeline 状态并推进 stage**

Decision-Ref: PDR-024、PDR-032、PDR-034
