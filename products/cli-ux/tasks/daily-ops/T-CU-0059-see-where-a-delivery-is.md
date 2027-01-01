---
task_id: T-CU-0059
slug: see-where-a-delivery-is
title: "我看出这次交付停在哪一步、下一步是什么"
journey_stage: daily-ops
audience: ["maintainer", "ai-coding-agent"]
task_type: 操作指南
decision_ref: PDR-032
last_updated: 2027-01-01
last_verified: 2027-01-01
intent_kind: operate
involved_features: ["popsicle"]
prerequisites:
  - "几个 issue 已合成议题"
limits:
  - "只说明，不推送、不建 PR、不合并"
  - "远端的事实取上次问到的，写明问的时间"
related_intents:
  - "cli-ux/coordination#PlaceDelivery"
  - "cli-ux/topic#AnswerNothingLeft"
related_next_tasks:
  - T-CU-0050
fact_cite:
  - "products/cli-ux/decisions/pdr/PDR-032-delivery-state-and-evidence-that-applies.md"
---

# 我看出这次交付停在哪一步、下一步是什么

## 本 task 可解答

- "issue 都关了，为什么还没算交付？"
- "合验之后又提交了，要不要重新验？"
- "是该推送，还是在等审批？"
- "我们不用 PR，怎么让工具知道？"

## 完成路径

1. `popsicle next`，或打开首页与议题页：写着停在哪一步、为什么、下一步的命令。
2. 标着“会改动远端”的（推送、建 PR），先得到用户同意再做。
3. 推送之后、或等别人期间，运行 `popsicle wrapup <议题>` 再问一次托管服务。
4. 不用 PR 的项目在 `.popsicle/project.yaml` 写 `workflow.delivery: push`；只提交到本地的写 `local`。

## 可观察的成功标志

- 成员都关闭而议题没收尾时，不会说“没有剩余工作”。
- 合验之后有新提交，显示“待重新合验”，写明验过的是哪个提交。
- 问不到托管服务时显示“不知道”与原因，不算通过。

## Related Next Tasks

- **T-CU-0050 - 确认这次交付真的结束了**

Decision-Ref: PDR-032
