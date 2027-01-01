---
task_id: T-CU-0041
slug: what-to-do-next
title: "我问现在该做哪个"
journey_stage: daily-ops
audience: ["maintainer", "ai-coding-agent"]
task_type: 操作指南
decision_ref: PDR-023
last_updated: 2027-01-01
last_verified: 2027-01-01
intent_kind: operate
involved_features: ["popsicle"]
prerequisites:
  - "项目已 popsicle init"
limits:
  - "只回答工作的先后，不管理会话"
related_intents:
  - "cli-ux/topic#AddDependency"
  - "cli-ux/topic#StartIssue"
  - "cli-ux/topic#OfferNext"
  - "cli-ux/team#OfferRunHere"
  - "cli-ux/topic#AnswerNothingLeft"
related_next_tasks:
  - T-CU-0004
fact_cite:
  - "products/cli-ux/decisions/pdr/PDR-023-topics-dependencies-and-joint-acceptance.md"
  - "products/cli-ux/decisions/pdr/PDR-029-team-copy-merge-and-cache.md"
  - "products/cli-ux/decisions/pdr/PDR-032-delivery-state-and-evidence-that-applies.md"
---

# 我问现在该做哪个

## 本 task 可解答

- "现在该做哪个 issue？"
- "为什么这个还不能开始，在等谁？"
- "B 要等 A 做完，怎么让工具知道？"
- "没有活了吗？"

## 完成路径

1. `popsicle issue depend PROJ-2 --on PROJ-1` 登记先后；新建时直接写 `popsicle issue create … --after PROJ-1`。
2. `popsicle next`，可加 `--topic` 或 `--product` 限定范围。
3. 回答是“做这个”时照给出的命令开始；是“暂时不能做”时看它等谁；是“没有剩余工作”时停下。
4. 成员都关闭的议题继续给出交付的下一步（重新合验、推送、收尾等），见 T-CU-0059。

## 可观察的成功标志

- 依赖没满足的 issue 不会作为“做这个”给出，强行 `issue start` 也被拒绝。
- 会成环的依赖被拒绝。
- 优先级高但还不能开始的，列在等待里。
- 目录在另一台机器上的 run 也列在等待里，写明在哪台。

## Related Next Tasks

- **T-CU-0004 - 查询 pipeline 状态并推进 stage**

Decision-Ref: PDR-023、PDR-030、PDR-032
