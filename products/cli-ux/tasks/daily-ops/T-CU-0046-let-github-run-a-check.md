---
task_id: T-CU-0046
slug: let-github-run-a-check
title: "我让 GitHub 跑一项检查，并用它的结果"
journey_stage: daily-ops
audience: ["maintainer", "ai-coding-agent"]
task_type: 操作指南
decision_ref: PDR-025
last_updated: 2026-12-31
last_verified: 2026-12-31
intent_kind: operate
involved_features: ["popsicle"]
prerequisites:
  - "已安装 gh 并登录"
limits:
  - "pull_request 事件检出的是临时合并提交，不能用"
related_intents:
  - "cli-ux/external#AcceptExternalResult"
  - "cli-ux/external#DelegateCheck"
related_next_tasks:
  - T-CU-0004
fact_cite:
  - "products/cli-ux/decisions/pdr/PDR-025-mainline-external-evidence-and-delegation.md"
---

# 我让 GitHub 跑一项检查，并用它的结果

## 本 task 可解答

- "CI 已经是绿的，能不能不在本机再跑？"
- "只有构建机跑得动的验收怎么办？"
- "为什么这份 CI 结果不算数？"

## 完成路径

1. 在工作流里执行 `popsicle check run <名字> --out <目录>` 并上传这个目录。
2. 在 `checks.<名字>.external` 写明这个工作流；要能触发就加 `dispatch: true`。
3. 推送提交，运行 `popsicle check delegate <名字> --run <run>`。
4. 完成后照常 `popsicle pipeline stage complete`，引擎核对来源后采用。

## 可观察的成功标志

- 记录写明工作流、运行编号与网址，以及排队、执行、取回的用时。
- 不采用时写明差哪一条。
- 没有声明来源的检查不受影响。

## Related Next Tasks

- **T-CU-0004 - 查询 pipeline 状态并推进 stage**

Decision-Ref: PDR-025
