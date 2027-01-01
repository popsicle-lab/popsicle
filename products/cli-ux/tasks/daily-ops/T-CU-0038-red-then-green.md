---
task_id: T-CU-0038
slug: red-then-green
title: "我先看到验收变红，再看到同一条规则变绿"
journey_stage: daily-ops
audience: ["maintainer", "ai-coding-agent"]
task_type: 操作指南
decision_ref: PDR-022
last_updated: 2027-01-01
last_verified: 2026-12-31
intent_kind: operate
involved_features: ["popsicle"]
prerequisites:
  - "项目绑定了 accept 与 accept-red"
limits:
  - "行为不变的重构流水线没有这一步"
  - "需要 intent-lang 0.7.0 或更新；0.6.0 的报告不写失败来源，不能当红灯证据"
related_intents:
  - "cli-ux/quality#ReadClauseFailure"
  - "cli-ux/quality#ProveRed"
  - "cli-ux/quality#ConfirmGreen"
related_next_tasks:
  - T-CU-0004
fact_cite:
  - "products/cli-ux/decisions/pdr/PDR-022-red-green-and-coverage-change.md"
  - "products/cli-ux/decisions/pdr/PDR-033-red-needs-an-observed-violation.md"
---

# 我先看到验收变红，再看到同一条规则变绿

## 本 task 可解答

- "红灯这一步该在什么时候做？"
- "编译失败、准备数据时出错，算不算红灯？"
- "我只改了一条旧规则，别的都通过，红灯能过吗？"
- "验收绿了，绿的是当初红的那条吗？"

## 完成路径

1. 交付 run 的第一个阶段 `red`：写好或更新目标 intent 的绑定，补上能编译的空实现：什么也不做、正常返回，不抛异常。
2. `popsicle pipeline stage complete red --run <run>`，引擎执行 `accept-red` 并按子句判定。
3. 没过时按原因处理：没有报告就修环境或编译；目标不在报告里就补绑定；子句没跑成就修准备或绑定；来源不明就换新版 intent-lang 重跑；没有子句被违反就检查新规则有没有约束到新行为。
4. 实现后完成 `verify`，引擎核对当初红的子句都已通过。

## 可观察的成功标志

- 检查记录列出被违反的子句，另列没能放到测试里的。
- 环境错误、准备或绑定出错、空测试、旧格式的失败不算红灯，写明各有几条。
- 还有红的子句没转绿时，验收失败并列出它们。

## Related Next Tasks

- **T-CU-0004 - 查询 pipeline 状态并推进 stage**

Decision-Ref: PDR-022、PDR-033
