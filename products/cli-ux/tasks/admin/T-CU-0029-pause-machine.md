---
task_id: T-CU-0029
slug: pause-machine
title: "我暂停本机接单，再恢复"
journey_stage: admin
audience: ["maintainer", "ai-coding-agent"]
task_type: 管理指南
decision_ref: PDR-016
last_updated: 2026-12-31
last_verified: 2026-12-31
intent_kind: operate
involved_features: ["machine"]
prerequisites:
  - "本机已登记（T-CU-0028）"
limits:
  - "暂停不终止在跑的任务"
  - "没有任务队列时，stage complete 直接执行的门禁不受暂停影响"
related_intents:
  - "cli-ux/machine#PauseMachine"
  - "cli-ux/machine#ResumeMachine"
  - "cli-ux/machine#RetireMachine"
  - "cli-ux/machine#OfferMachineToProject"
related_next_tasks:
  - T-CU-0028
fact_cite:
  - "products/cli-ux/decisions/pdr/PDR-016-machine-management.md"
---

# 我暂停本机接单，再恢复

## 本 task 可解答

- "机器要留给别的事，怎么让它先不接新任务？"
- "暂停会不会杀掉正在跑的任务？"
- "这台机器现在为什么不接单？"
- "这台机器以后不用了，怎么标记？"

## 完成路径

1. `popsicle machine pause --reason "<原因>"`。所有关联的项目立即看到不可接单和这条原因。
2. 在任一项目里 `popsicle machine show` 查看原因与暂停时间。
3. `popsicle machine resume` 恢复接单。
4. 以后不再使用的机器用 `popsicle machine retire --reason "<原因>"` 停用；要重新使用时同样 `resume`。

## 可观察的成功标志

- 暂停后两个项目里 `can_accept` 都是 false，原因含 `paused` 与填写的说明；恢复后都是 true。
- 暂停期间重新登记本机，状态仍是暂停。

形式化定义：[`machine.intent`](../../intents/machine.intent)。

## Related Next Tasks

- **[T-CU-0028 - 登记本机，让几个项目共用](T-CU-0028-register-machine.md)**

Decision-Ref: PDR-016
