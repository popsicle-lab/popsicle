---
task_id: T-CU-0040
slug: deliver-a-topic
title: "我把几个 issue 合成一次交付"
journey_stage: daily-ops
audience: ["maintainer", "ai-coding-agent"]
task_type: 操作指南
decision_ref: PDR-023
last_updated: 2026-12-31
last_verified: 2026-12-31
intent_kind: operate
involved_features: ["popsicle"]
prerequisites:
  - "项目已 popsicle init"
limits:
  - "共用目录只在一台机器上"
related_intents:
  - "cli-ux/topic#TakeDirectory"
  - "cli-ux/topic#DeliverFromDirectory"
related_next_tasks:
  - T-CU-0004
fact_cite:
  - "products/cli-ux/decisions/pdr/PDR-023-topics-dependencies-and-joint-acceptance.md"
---

# 我把几个 issue 合成一次交付

## 本 task 可解答

- "几个 issue 能不能共用一个分支和 PR？"
- "两个 issue 会不会同时改同一个目录？"
- "我接手别人做了一半的目录，他还能继续交吗？"
- "想并行写怎么办？"

## 完成路径

1. `popsicle topic create "<标题>" --issues PROJ-1,PROJ-2,PROJ-3`。
2. 用 `popsicle issue start <KEY>` 开始成员；第一个会建好共用的 worktree 与分支 `topic/<议题>`。
3. 要接手被占用的目录，用 `popsicle worktree take --run <run>`；要并行写，开始时加 `--worktree` 另开子目录。
4. `popsicle topic show <议题>` 看进度、目录、分支与 PR。

## 可观察的成功标志

- 目录被占用时，另一个成员开始会被拒绝，并写明是谁在写。
- 接手之后，原来的 run 完成阶段会被拒绝。
- 单个 issue 的用法不变。

## Related Next Tasks

- **T-CU-0004 - 查询 pipeline 状态并推进 stage**

Decision-Ref: PDR-023
