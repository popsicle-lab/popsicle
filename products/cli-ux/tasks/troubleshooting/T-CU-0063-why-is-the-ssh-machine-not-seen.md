---
task_id: T-CU-0063
slug: why-is-the-ssh-machine-not-seen
title: "我查清为什么看不到开发机，并让它恢复"
journey_stage: troubleshooting
audience: ["maintainer", "ai-coding-agent"]
task_type: 故障排查
decision_ref: PDR-038
last_updated: 2027-01-02
last_verified: 2027-01-02
intent_kind: diagnose
involved_features: ["machine", "queue"]
prerequisites:
  - "已经或正要登记一台 SSH 开发机（T-CU-0062）"
limits:
  - "popsicle 不修 SSH 设置、不装远端软件，只说明该做什么"
related_intents:
  - "cli-ux/ssh-view#LookAtSshMachine"
  - "cli-ux/ssh-view#ConfirmSshMachine"
  - "cli-ux/ssh-view#AnswerSnapshot"
  - "cli-ux/ssh-view#ShowKeptJobs"
related_next_tasks:
  - T-CU-0062
fact_cite:
  - "products/cli-ux/decisions/pdr/PDR-037-view-ssh-machines-from-here.md"
  - "products/cli-ux/decisions/pdr/PDR-038-jobs-without-details-by-source.md"
---

# 我查清为什么看不到开发机，并让它恢复

## 本 task 可解答

- "开发机掉线了，上面的任务是不是失败了？"
- "这些数据是什么时候的？"
- "该升级哪一端？"
- "它说身份变了，是什么意思？"

## 完成路径

1. 执行 `popsicle machine list`，看那台机器下面的原因与下一步。
2. 按原因处理：

| 原因 | 谁来做什么 |
|---|---|
| 超时、解析不到、被拒绝、断开 | 在终端里试 `ssh <别名>`；恢复后再看一次就会更新 |
| 认证失败 | 让 `ssh <别名>` 不用输密码就能登录，例如把密钥加进 ssh-agent |
| 主机密钥未知或已变 | 先核实是不是那台机器，再在终端里用 `ssh` 处理；popsicle 不替你放行 |
| 没装、要升级远端 | 在开发机上安装或升级 popsicle；0.15.0 及更早的版本要升级 |
| 要升级本机 | 升级本机的 popsicle |
| 没有登记 | 在开发机上执行 `popsicle machine register` |
| 身份变了 | 核实后执行它给出的 `popsicle machine confirm --ssh <别名> --identity <摘要>` |

## 可观察的成功标志

- 一台看不到时，本机与别的机器照常列出。
- 看不到的机器保留上次的内容并标为过期，写明最近一次成功的时间；在跑的任务不会变成失败。
- 断线期间在本机清掉一个项目，它的任务不再列出，改为计入没有详情的数目，总数不变。
- 恢复后同一条记录自动更新，没有多出一条。

形式化定义：[`ssh-view.intent`](../../intents/ssh-view.intent)。

Decision-Ref: PDR-038
