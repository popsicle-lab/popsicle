---
task_id: T-CU-0048
slug: keep-a-question-until-it-is-decided
title: "我把要人决定的问题留到有答案"
journey_stage: daily-ops
audience: ["maintainer", "ai-coding-agent"]
task_type: 操作指南
decision_ref: PDR-026
last_updated: 2027-01-01
last_verified: 2027-01-01
intent_kind: operate
involved_features: ["popsicle"]
prerequisites:
  - "项目已 popsicle init"
limits:
  - "popsicle 不验证“谁定的”是不是本人"
related_intents:
  - "cli-ux/coordination#AnswerDecision"
  - "cli-ux/coordination#ShelveDecision"
  - "cli-ux/coordination#WorkOnIssue"
  - "cli-ux/team#MergeSharedRecord"
related_next_tasks:
  - T-CU-0004
fact_cite:
  - "products/cli-ux/decisions/pdr/PDR-026-decisions-events-wrapup-and-traces.md"
---

# 我把要人决定的问题留到有答案

## 本 task 可解答

- "这个问题问过谁、定了没有？"
- "等决定的时候，别的能不能先做？"
- "先放一放，以后什么时候再提？"
- "这个决定是谁定的？"

## 完成路径

1. `popsicle decision ask "<问题>" --issue <KEY> --option "<A>" --option "<B>"`。
2. 继续做 `popsicle next` 给出的其他工作。
3. 有人决定后 `popsicle decision answer <id> --option 2 --by <谁> --reason "<理由>"`。
4. 要先放着，用 `popsicle decision shelve <id> --reason "<原因>" --until "<条件>"`。

## 可观察的成功标志

- 有未决定的问题时，关联的 issue 不能开始，也不能完成阶段。
- 同一个会话自问自答会被标出来。
- 已决定的不能改，只能另提一个。

## Related Next Tasks

- **T-CU-0004 - 查询 pipeline 状态并推进 stage**

Decision-Ref: PDR-026
