---
task_id: T-CU-0051
slug: see-how-steps-go-wrong
title: "我看多步操作怎么走到坏结果，实现会不会也这样"
journey_stage: troubleshooting
audience: ["maintainer", "ai-coding-agent"]
task_type: 操作指南
decision_ref: PDR-026
last_updated: 2027-01-01
last_verified: 2026-12-31
intent_kind: operate
involved_features: ["popsicle"]
prerequisites:
  - "intent-lang 0.6.0 或更新"
limits:
  - "界内没找到反例不等于安全"
related_intents:
  - "cli-ux/coordination#AcceptTraces"
  - "cli-ux/coordination#ListReplays"
related_next_tasks:
  - T-CU-0004
fact_cite:
  - "products/cli-ux/decisions/pdr/PDR-026-decisions-events-wrapup-and-traces.md"
  - "products/cli-ux/decisions/pdr/PDR-036-replays-by-check.md"
---

# 我看多步操作怎么走到坏结果，实现会不会也这样

## 本 task 可解答

- "每个操作单独看都对，合起来为什么会错？"
- "这个结论的范围有多大？"
- "真实实现也会坏吗？"

## 完成路径

1. 把 `intent explore` 与 `intent replay` 绑定成检查，工件写到 `{evidence_dir}`。
2. 完成带这个检查的阶段，或看 `popsicle product traces <产品>` 与网页“推演”。
3. 看最短的步骤；回放复现的，修实现；没复现的，看从哪一步开始不同。

## 可观察的成功标志

- 写明模型的上限与没有打开的故障。
- 推演、回放、验收分开显示。
- 几个检查回放过同一份反例时，各自都列出来。
- 工具或版本不支持时写明原因。

## Related Next Tasks

- **T-CU-0004 - 查询 pipeline 状态并推进 stage**

Decision-Ref: PDR-026、PDR-036
