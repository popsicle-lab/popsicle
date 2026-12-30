---
task_id: T-CU-0034
slug: why-is-my-check-waiting
title: "我查清检查为什么没跑、为什么失败，再取消或重试"
journey_stage: troubleshooting
audience: ["maintainer", "ai-coding-agent"]
task_type: 操作指南
decision_ref: PDR-020
last_updated: 2026-12-31
last_verified: 2026-12-31
intent_kind: operate
involved_features: ["popsicle"]
prerequisites:
  - "有检查写了 background: true"
limits:
  - "只能看到本机的队列"
related_intents:
  - "cli-ux/queue#ReconcileAttempt"
  - "cli-ux/queue#CancelJob"
related_next_tasks:
  - T-CU-0004
fact_cite:
  - "products/cli-ux/decisions/pdr/PDR-020-background-checks-and-local-queue.md"
---

# 我查清检查为什么没跑、为什么失败，再取消或重试

## 本 task 可解答

- "为什么我的检查还没开始？"
- "谁占着名额？"
- "失败是代码问题还是环境问题？"
- "怎么取消，怎么重跑？"

## 完成路径

1. `popsicle queue list` 列出排队、在跑和最近结束的任务与等待原因。
2. `popsicle queue show <任务>` 查看每次尝试的机器、排队与执行时间、结局与日志。
3. 没有兼容的机器时按原因改配置；兼容的机器正忙时等待即可。
4. `popsicle queue cancel <任务>` 取消，`popsicle queue retry <任务>` 重跑。

## 可观察的成功标志

- 等待原因写明缺什么或被谁占用。
- 代码失败、环境失败、中断、取消、超时各不相同。
- 杀掉调度进程后任务不丢，名额不被重复占用。

## Related Next Tasks

- **T-CU-0004 - 查询 pipeline 状态并推进 stage**

Decision-Ref: PDR-020
