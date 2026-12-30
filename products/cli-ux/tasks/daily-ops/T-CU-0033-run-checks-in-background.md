---
task_id: T-CU-0033
slug: run-checks-in-background
title: "我让检查在后台跑，断开会话也不停"
journey_stage: daily-ops
audience: ["maintainer", "ai-coding-agent"]
task_type: 操作指南
decision_ref: PDR-020
last_updated: 2026-12-31
last_verified: 2026-12-31
intent_kind: operate
involved_features: ["popsicle"]
prerequisites:
  - "本机已登记并关联项目（T-CU-0028）"
limits:
  - "只在本机执行"
  - "工作区要先提交干净"
related_intents:
  - "cli-ux/queue#SubmitCheck"
  - "cli-ux/queue#StartAttempt"
  - "cli-ux/queue#FinishAttempt"
  - "cli-ux/queue#ProveWithJobResult"
related_next_tasks:
  - T-CU-0004
fact_cite:
  - "products/cli-ux/decisions/pdr/PDR-020-background-checks-and-local-queue.md"
---

# 我让检查在后台跑，断开会话也不停

## 本 task 可解答

- "会话断了，检查会不会停？"
- "跑检查的时候我能继续改代码吗？"
- "又提交了一次，旧的检查还算数吗？"
- "怎么等它跑完再完成阶段？"

## 完成路径

1. 在 `.popsicle/project.yaml` 给检查写 `background: true`，按需写 `resources`、`timeout_minutes`、`retries`、`preflight`。
2. 提交改动，执行 `popsicle pipeline stage complete <stage> --run <run>`。检查进入队列，命令返回任务号；加 `--wait` 则等到结束。
3. `popsicle queue show <任务>` 查看进度与日志位置。
4. 任务通过后再执行一次 `stage complete`，直接采用它的结果。

## 可观察的成功标志

- 关掉发起的终端后任务照常跑完。
- 重复执行 `stage complete` 不产生第二个任务。
- 有新提交时，没开始的旧任务被取消，旧提交的结果不能完成新提交的阶段。

## Related Next Tasks

- **T-CU-0004 - 查询 pipeline 状态并推进 stage**

Decision-Ref: PDR-020
