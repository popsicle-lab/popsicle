---
task_id: T-CU-0031
slug: describe-spec-changes
title: "我把规格改了什么写进 PR"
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
  - "需要输出 intent.impact v2 的 intent-lang"
related_intents:
  - "cli-ux/artifacts#DescribeSpecChanges"
related_next_tasks:
  - T-CU-0004
fact_cite:
  - "products/cli-ux/decisions/pdr/PDR-018-intent-artifacts-and-spec-changes.md"
---

# 我把规格改了什么写进 PR

## 本 task 可解答

- "这个 PR 改了哪些规则？"
- "哪些原来能成功的调用会被拒绝？"
- "保证变多了还是变少了？"
- "为什么有的操作判断不了？"

## 完成路径

1. `popsicle product changes <产品> --run <run>` 对照 run 的起点与当前工作区；没有 run 时用 `--base <提交>`。
2. 先看「可能拒绝原来接受的调用」与「保证减弱」，再看判断不了的原因。
3. 把输出放进 PR 正文；`--format json` 含完整数据与原始工件的位置。

## 可观察的成功标志

- 输出列出每个有变化的操作、受影响的目标与例子。
- 只换写法的操作标为含义没变。
- 装的 intent 太旧时写明已装版本与需要的协议版本，不给部分结果。

## Related Next Tasks

- **T-CU-0004 - 查询 pipeline 状态并推进 stage**

Decision-Ref: PDR-018
