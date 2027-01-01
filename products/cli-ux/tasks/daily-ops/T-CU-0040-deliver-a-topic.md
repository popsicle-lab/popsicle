---
task_id: T-CU-0040
slug: deliver-a-topic
title: "我把几个 issue 合成一次交付"
journey_stage: daily-ops
audience: ["maintainer", "ai-coding-agent"]
task_type: 操作指南
decision_ref: PDR-030
last_updated: 2027-01-01
last_verified: 2026-12-31
intent_kind: operate
involved_features: ["popsicle"]
prerequisites:
  - "项目已 popsicle init"
limits:
  - "共用目录只在一台机器上"
related_intents:
  - "cli-ux/topic#JoinTopic"
  - "cli-ux/topic#StartInTopic"
  - "cli-ux/topic#TakeDirectory"
  - "cli-ux/topic#DeliverFromDirectory"
related_next_tasks:
  - T-CU-0004
fact_cite:
  - "products/cli-ux/decisions/pdr/PDR-023-topics-dependencies-and-joint-acceptance.md"
  - "products/cli-ux/decisions/pdr/PDR-030-topics-in-the-state-db.md"
---

# 我把几个 issue 合成一次交付

## 本 task 可解答

- "几个 issue 能不能共用一个分支和 PR？"
- "两个 issue 会不会同时改同一个目录？"
- "我接手别人做了一半的目录，他还能继续交吗？"
- "议题做到一半，还能再加一个 issue 吗？"
- "议题和 issue 的关系存在哪里？"

## 完成路径

1. `popsicle topic create "<标题>" --issues PROJ-1,PROJ-2,PROJ-3`。
2. 用 `popsicle issue start <KEY>` 开始成员；第一个会建好共用的 worktree 与分支 `topic/<议题>`。
3. 做到一半要加 issue：`popsicle topic add <议题> --issue <KEY>`，或 `popsicle issue create … --topic <议题>`。
4. 要接手被占用的目录，用 `popsicle worktree take --run <run>`。
5. `popsicle topic show <议题>` 看进度、目录、分支与 PR。

## 可观察的成功标志

- 目录被占用时，另一个成员开始会被拒绝，并写明是谁在写。
- 接手之后，原来的 run 完成阶段会被拒绝。
- 议题只有一个 worktree；成员要求另开时被拒绝。
- 没关闭的议题随时能追加；追加后要等新成员到齐再合验。
- `popsicle issue show <KEY>` 写明它属于哪个议题。
- 单个 issue 的用法不变。

## Related Next Tasks

- **T-CU-0004 - 查询 pipeline 状态并推进 stage**

Decision-Ref: PDR-023、PDR-030
