---
task_id: T-CU-0062
slug: see-ssh-machines-from-here
title: "我在本机一处看清 SSH 开发机和它的队列"
journey_stage: admin
audience: ["maintainer", "ai-coding-agent"]
task_type: 管理指南
decision_ref: PDR-038
last_updated: 2027-01-02
last_verified: 2027-01-02
intent_kind: operate
involved_features: ["machine", "queue"]
prerequisites:
  - "终端里 ssh <别名> 不用输密码就能登录"
  - "两端都装了带 machine snapshot 的 popsicle，开发机上已执行 popsicle machine register"
limits:
  - "只能看，不能在本机暂停、取消、重试或派单"
  - "只看得到 Popsicle 的任务；GitHub runner、手工锁与其它负载不在内"
  - "只列本机有的项目的任务细节，别的只有数目；这是显示范围，不是查看权限"
related_intents:
  - "cli-ux/ssh-view#AddSshMachine"
  - "cli-ux/ssh-view#RemoveSshMachine"
  - "cli-ux/ssh-view#ShareJobs"
  - "cli-ux/ssh-view#AnswerSnapshot"
  - "cli-ux/ssh-view#ShowKeptJobs"
related_next_tasks:
  - T-CU-0063
  - T-CU-0056
fact_cite:
  - "products/cli-ux/decisions/pdr/PDR-037-view-ssh-machines-from-here.md"
  - "products/cli-ux/decisions/pdr/PDR-038-jobs-without-details-by-source.md"
---

# 我在本机一处看清 SSH 开发机和它的队列

## 本 task 可解答

- "开发机上排着什么、正在跑什么？"
- "这条任务在哪台机器上？"
- "它没有任务，是不是就空着？"
- "除了列出来的，它上面还有几个任务？"
- "这个项目在那台机器上能不能接单？"

## 完成路径

1. 在本机登记一次：`popsicle machine add --ssh <别名>`。它告诉你对方是谁、装的什么版本。
2. 打开网页的“机器与队列”，或执行 `popsicle machine list`、`popsicle queue list`。本机与开发机列在一起，开发机的任务写作 `<别名>/<任务>`。
3. 只看本机用 `--local`；不想等连接用 `--cached`。
4. 不再看它时 `popsicle machine remove --ssh <别名>`。开发机上什么都不会变。

## 可观察的成功标志

- 一台机器只有一条，即使有两个别名指向它；两台同名的机器分开列。
- 每台开发机写明最近一次看到的时间。
- 每台开发机写明没有详情的任务有几个在跑、几个排队；网页队列页与 `queue list` 的数一样。
- 没有任务时写“没有 Popsicle 任务”，不写空闲；磁盘写明是 Popsicle 文件所在的卷。
- 没有登记开发机时，三处输出与以前一样。

形式化定义：[`ssh-view.intent`](../../intents/ssh-view.intent)。

## Related Next Tasks

- **[T-CU-0063 - 查清为什么看不到开发机](../troubleshooting/T-CU-0063-why-is-the-ssh-machine-not-seen.md)**
- **[T-CU-0056 - 看出哪台构建机忙、检查的日志说了什么](T-CU-0056-see-which-machine-is-busy.md)**

Decision-Ref: PDR-038
