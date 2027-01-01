---
task_id: T-CU-0056
slug: see-which-machine-is-busy
title: "我看出哪台构建机忙、检查的日志说了什么"
journey_stage: admin
audience: ["maintainer", "ai-coding-agent"]
task_type: 操作指南
decision_ref: PDR-031
last_updated: 2027-01-01
last_verified: 2027-01-01
intent_kind: operate
involved_features: ["popsicle"]
prerequisites:
  - "本机已登记（popsicle machine register）"
limits:
  - "只有最近一次观察，没有历史负载"
related_intents:
  - "cli-ux/queue#ListJobs"
  - "cli-ux/queue#ReadLog"
related_next_tasks:
  - T-CU-0034
fact_cite:
  - "products/cli-ux/decisions/pdr/PDR-031-machines-specs-and-project-pages.md"
---

# 我看出哪台构建机忙、检查的日志说了什么

## 本 task 可解答

- "哪台机器满了，哪台还能接？"
- "这台为什么不接单？"
- "这次检查失败，日志最后说了什么？"
- "队列里一共跑过多少，我看到的是全部吗？"

## 完成路径

1. 打开网页的“机器与队列”，先看顶部汇总，再看表里排在前面的机器。
2. 点开一台，看它在跑什么、资源与不能接单的原因；需要时填上原因暂停。
3. 切到“队列”，按状态筛选，点开一个任务直接读日志；命令行用 `popsicle queue log <任务>`。

## 可观察的成功标志

- 不能接单的与资源紧的机器排在前面，并写明原因。
- 列表写明还有多少个结束的任务没列出，可以继续加载。
- 日志给出最后一段，截断时写明；还在跑的任务说明要等它结束。

## Related Next Tasks

- **T-CU-0034 - 查清检查为什么没跑、为什么失败，再取消或重试**

Decision-Ref: PDR-031
