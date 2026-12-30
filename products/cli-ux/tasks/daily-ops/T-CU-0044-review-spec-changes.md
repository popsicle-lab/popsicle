---
task_id: T-CU-0044
slug: review-spec-changes
title: "我评审这次规格变更影响谁"
journey_stage: daily-ops
audience: ["maintainer", "ai-coding-agent"]
task_type: 操作指南
decision_ref: PDR-024
last_updated: 2026-12-31
last_verified: 2026-12-31
intent_kind: operate
involved_features: ["popsicle"]
prerequisites:
  - "已安装 intent"
limits:
  - "需要能输出 intent.impact v2 的 intent-lang"
related_intents:
  - "cli-ux/map#GroupSpecChanges"
related_next_tasks:
  - T-CU-0004
fact_cite:
  - "products/cli-ux/decisions/pdr/PDR-024-product-map-and-pages.md"
---

# 我评审这次规格变更影响谁

## 本 task 可解答

- "哪些旧调用方会被拒绝？"
- "哪些承诺变弱或删掉了？"
- "变了的规则现在验过吗？"

## 完成路径

1. 打开网页的“规格变更”，选产品与起点提交；命令行用 `popsicle product changes <产品>`。
2. 先看“可能拒绝旧调用方”与“承诺减弱或删除”，读例子。
3. “不确定”的要人判断，页面写明原因。

## 可观察的成功标志

- 四组变化分开列出，不只有一个总数。
- 每条变化带受影响的承诺与当前证据。

## Related Next Tasks

- **T-CU-0004 - 查询 pipeline 状态并推进 stage**

Decision-Ref: PDR-024
