---
task_id: T-CU-0035
slug: manage-packs
title: "我统一安装、选择和升级技能包"
journey_stage: admin
audience: ["maintainer", "ai-coding-agent"]
task_type: 操作指南
decision_ref: PDR-021
last_updated: 2026-12-31
last_verified: 2026-12-31
intent_kind: operate
involved_features: ["popsicle"]
prerequisites:
  - "项目已 popsicle init"
limits:
  - "选择不写进项目仓库"
related_intents:
  - "cli-ux/pack#LockPack"
  - "cli-ux/pack#OpenLockedPack"
  - "cli-ux/pack#RemovePack"
  - "cli-ux/pack#ContinueOldRun"
related_next_tasks:
  - T-CU-0004
fact_cite:
  - "products/cli-ux/decisions/pdr/PDR-021-packs-and-work-orders.md"
---

# 我统一安装、选择和升级技能包

## 本 task 可解答

- "升级技能包会不会影响正在做的 issue？"
- "这个项目用的是哪个版本的技能？"
- "怎么换成另一套流程？"
- "为什么说包不在或内容不符？"
- "升级 popsicle 之前开的 run 还能接着做吗？"

## 完成路径

1. `popsicle pack list` 查看已安装的包、版本、摘要与谁在用。
2. `popsicle pack install <目录或 git 地址>` 安装；已有的版本保留。
3. `popsicle pack use <包>[@<版本>]` 设为项目默认，加 `--issue <KEY>` 只对一个 issue 生效；`--built-in` 回到内嵌包。
4. `popsicle pack update <包>` 从原来的来源取新版本，再 `pack use` 启用。
5. `popsicle pack remove <包>@<版本>` 移除不再使用的版本。

## 可观察的成功标志

- 安装或启用新版本后，进行中的 run 的 `pipeline next` 仍显示锁定的版本。
- 删除或改动 run 所需的包后，`pipeline next` 与 `stage complete` 报错并写明怎么装回。
- 换成只有一个技能的极简包，能走完一个 run。
- 升级 popsicle 之前开的 run 按开始时的阶段走完，`popsicle next` 照常工作。

## Related Next Tasks

- **T-CU-0004 - 查询 pipeline 状态并推进 stage**

Decision-Ref: PDR-021、PDR-028
