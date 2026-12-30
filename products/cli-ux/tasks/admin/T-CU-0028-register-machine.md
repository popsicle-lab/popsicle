---
task_id: T-CU-0028
slug: register-machine
title: "我把本机登记成一台机器，让几个项目共用"
journey_stage: admin
audience: ["maintainer", "ai-coding-agent"]
task_type: 管理指南
decision_ref: PDR-016
last_updated: 2026-12-31
last_verified: 2026-12-31
intent_kind: operate
involved_features: ["machine", "project"]
prerequisites:
  - "项目已 popsicle init"
limits:
  - "只能登记正在执行命令的这台机器"
  - "登记信息保存在本机，不同步到团队服务端"
related_intents:
  - "cli-ux/machine#RegisterMachine"
  - "cli-ux/machine#RenameMachine"
  - "cli-ux/machine#OfferMachineToProject"
related_next_tasks:
  - T-CU-0029
fact_cite:
  - "products/cli-ux/decisions/pdr/PDR-016-machine-management.md"
---

# 我把本机登记成一台机器，让几个项目共用

## 本 task 可解答

- "这是哪台机器，哪些项目能用它？"
- "两个项目用的是不是同一台机器，会不会算成两份资源？"
- "改了机器名字，原来的关联还在吗？"
- "这个项目为什么不能用这台机器？"

## 前提与限制

机器有一个固定标识和一个可改的显示名。项目用 `workspace_id` 识别，同一仓库的多个 worktree 是同一个项目。没有关联的项目看得到机器，但不能使用。

## 完成路径

1. 登记本机：`popsicle machine register --name <显示名>`。不写名字时用主机名。再执行一次返回同一条记录。
2. 在每个要使用它的项目目录里执行 `popsicle machine link`。
3. `popsicle machine show` 查看本机：资源总量、可用量与观测时间、管理状态、已关联的项目，以及当前项目能否使用和原因。
   `popsicle machine list` 列出全部机器；`--format json` 输出结构化数组。
4. 需要时用 `popsicle machine rename <新名字>` 改名，用 `popsicle machine unlink` 收回当前项目的使用权。

## 可观察的成功标志

- 项目 A 与 B 里 `machine show` 给出同一个 `id`；反复登记后 `machine list` 仍只有一条。
- 改名后 `id` 与关联的项目不变。
- 没有关联的项目里 `can_accept` 为 false，原因含 `not_linked`。
- 读不到的资源显示未知。

形式化定义：[`machine.intent`](../../intents/machine.intent)。

## Related Next Tasks

- **[T-CU-0029 - 暂停本机接单，再恢复](T-CU-0029-pause-machine.md)**

Decision-Ref: PDR-016
