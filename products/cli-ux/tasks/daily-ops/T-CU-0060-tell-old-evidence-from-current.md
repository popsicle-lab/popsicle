---
task_id: T-CU-0060
slug: tell-old-evidence-from-current
title: "我分得清现在成立，还是以前验过"
journey_stage: daily-ops
audience: ["maintainer", "ai-coding-agent"]
task_type: 操作指南
decision_ref: PDR-032
last_updated: 2027-01-01
last_verified: 2027-01-01
intent_kind: diagnose
involved_features: ["popsicle"]
prerequisites:
  - "项目绑定了验收检查"
limits:
  - "只说明证据适不适用，不重新验收"
related_intents:
  - "cli-ux/map#JudgeEvidence"
  - "cli-ux/map#ShowClause"
  - "cli-ux/map#SummarizeRules"
related_next_tasks:
  - T-CU-0043
fact_cite:
  - "products/cli-ux/decisions/pdr/PDR-032-delivery-state-and-evidence-that-applies.md"
---

# 我分得清现在成立，还是以前验过

## 本 task 可解答

- "七条都通过，是现在的代码通过吗？"
- "提交没变，为什么还说不适用？"
- "没有证据和没证明差在哪？"
- "检查通过了，是每条都验过，还是策略放行？"

## 完成路径

1. 打开网页的“产品”，或运行 `popsicle product map <产品>`。
2. “成立”只用于当前提交上的证据；“曾经成立”旁边写着不适用的原因：提交、工作区、检查配置、环境或报告。
3. 要变成“成立”，在当前提交上重新验收。

## 可观察的成功标志

- 新提交之后，原来成立的规则显示为“曾经成立”，不再是绿色。
- 换了工具版本或改了检查命令，同一提交的旧结果也不算当前的。
- 按策略放行的检查写明还有几条没证明。

## Related Next Tasks

- **T-CU-0043 - 看出产品承诺了什么、哪些验过**

Decision-Ref: PDR-032
