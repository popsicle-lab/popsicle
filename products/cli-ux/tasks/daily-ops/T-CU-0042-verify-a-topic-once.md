---
task_id: T-CU-0042
slug: verify-a-topic-once
title: "我让整个议题只合验一次"
journey_stage: daily-ops
audience: ["maintainer", "ai-coding-agent"]
task_type: 操作指南
decision_ref: PDR-023
last_updated: 2026-12-31
last_verified: 2026-12-31
intent_kind: operate
involved_features: ["popsicle"]
prerequisites:
  - "已有议题（T-CU-0040）"
limits:
  - "项目要绑定 accept"
related_intents:
  - "cli-ux/topic#VerifyTopic"
  - "cli-ux/topic#CompleteMember"
related_next_tasks:
  - T-CU-0004
fact_cite:
  - "products/cli-ux/decisions/pdr/PDR-023-topics-dependencies-and-joint-acceptance.md"
---

# 我让整个议题只合验一次

## 本 task 可解答

- "每个 issue 都要跑一遍完整验收吗？"
- "合验失败了，该谁修？"
- "修完以后，之前通过的还算数吗？"
- "协议改动想先单独验，怎么办？"

## 完成路径

1. 成员做到 `verify` 阶段照常写文档并 `stage complete`，它会停在待合验。
2. 全部成员都到了之后，在议题目录里 `popsicle topic verify <议题>`。
3. 不通过时看退回的 issue 与子句，修好、提交，再合验一次。
4. 高风险的成员加入时写 `--alone`，或在 `workflow.verify_alone` 里列出路径。

## 可观察的成功标志

- 三个成员只执行一次合验检查。
- 一个成员不过时，没有成员完成。
- 新提交之后，旧的合验结果不能放行。

## Related Next Tasks

- **T-CU-0004 - 查询 pipeline 状态并推进 stage**

Decision-Ref: PDR-023
