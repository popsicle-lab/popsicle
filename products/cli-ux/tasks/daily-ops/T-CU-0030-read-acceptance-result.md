---
task_id: T-CU-0030
slug: read-acceptance-result
title: "我看懂一次验收到底验了什么"
journey_stage: daily-ops
audience: ["maintainer", "ai-coding-agent"]
task_type: 操作指南
decision_ref: PDR-018
last_updated: 2026-12-31
last_verified: 2026-12-31
intent_kind: operate
involved_features: ["popsicle"]
prerequisites:
  - "项目已 popsicle init"
limits:
  - "只读证据目录里本次检查写出的报告"
related_intents:
  - "cli-ux/artifacts#AcceptCheckNeedsKnownReport"
  - "cli-ux/artifacts#ReportUnprovenClauses"
related_next_tasks:
  - T-CU-0004
fact_cite:
  - "products/cli-ux/decisions/pdr/PDR-018-intent-artifacts-and-spec-changes.md"
---

# 我看懂一次验收到底验了什么

## 本 task 可解答

- "验收通过了，是不是每条规则都验过？"
- "哪些子句没触发、哪些要人工确认？"
- "报告是旧版本的，为什么不显示未触发？"
- "为什么说不支持这个报告版本？"

## 完成路径

1. 照常完成带 `accept` 检查的阶段。
2. `popsicle pipeline status --run <run> --format json` 的 `checks[].acceptance` 给出各类子句条数、报告份数、协议版本与工具版本。
3. `status` 是这次检查过没过；`acceptance.policy` 是报告自己的门禁结论。宽松策略可以放行没验过的子句。
4. 提示不支持的报告版本时，升级 popsicle，或换回产出受支持版本的 intent。

## 可观察的成功标志

- 有没证明成立的子句时，`detail` 写明条数。
- v1 报告的「未触发」显示未提供，不是 0。
- 不支持的报告版本使检查失败，原因写明工件与版本。

## Related Next Tasks

- **T-CU-0004 - 查询 pipeline 状态并推进 stage**

Decision-Ref: PDR-018
