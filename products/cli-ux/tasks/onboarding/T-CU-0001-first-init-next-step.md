---
task_id: T-CU-0001
slug: first-init-next-step
title: "我第一次初始化 popsicle-new 并看到下一步"
journey_stage: onboarding
audience: ["ai-coding-agent", "maintainer"]
task_type: 操作指南
decision_ref: PDR-001
last_updated: 2026-06-09
last_verified: ~
intent_kind: produce
involved_features: ["init", "intent-coder", "pipelines"]
prerequisites:
  - "空仓库或未初始化 workspace"
limits:
  - "不覆盖 cloud sync / 网页 UI"
related_intents:
  - "acceptance.intent#InitShowsNextStep"
related_next_tasks:
  - T-CU-0002
fact_cite: []
---

# 我第一次初始化 popsicle-new 并看到下一步

## 本 task 可解答

- "我第一次跑 popsicle init 后下一步是什么？"
- "intent-coder 模块是怎么进入 workspace 的？"
- "AI agent 怎么知道接下来跑哪个 pipeline？"

## 前提与限制

你需要先有一个本地 repo。此 task 不覆盖 sync/cloud/网页 UI。

## 完成路径

1. 运行 `popsicle init` 初始化 `.popsicle/`。
2. 输出写明使用的技能包与版本，下一步建议是 `issue create`。
3. 运行 `popsicle doctor --format json` 查看 `pack`。
4. 运行 `popsicle guide pipelines` 选流水线，它写明先读哪份指引。

## 可观察的成功标志

初始化后 CLI 返回非空 next step，且 `pipeline` / `tool run intent-validate` 能读取 workspace 状态。

## Related Next Tasks

- T-CU-0002

## Charter Compliance

- [x] frontmatter 必填字段齐全
- [x] 文件长度 ≤ 150 行
- [x] title 是完整第一人称句子
- [x] 「本 task 可解答」3 个用户原话问句
- [x] 完成路径无 if-else 分支
- [x] Related Next Tasks ≥ 1
