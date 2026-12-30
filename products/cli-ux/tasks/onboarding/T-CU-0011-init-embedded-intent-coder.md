---
task_id: T-CU-0011
slug: init-embedded-intent-coder
title: "我在全新目录 init 后自动获得 intent-coder 模块"
journey_stage: onboarding
audience: ["ai-coding-agent", "end-user"]
task_type: 操作指南
decision_ref: PDR-021
last_updated: 2026-12-31
last_verified: ~
intent_kind: produce
involved_features: ["init", "intent-coder", "pack"]
prerequisites:
  - "已安装 popsicle CLI（含 ADR-017 嵌入 bundle）"
limits:
  - "仓库根有 intent-coder/ 时直接用它，不用内嵌包"
related_intents:
  - "acceptance.intent#InitInstallsEmbeddedIntentCoder"
related_next_tasks:
  - T-CU-0001
  - T-CU-0002
fact_cite:
  - "products/cli-ux/decisions/adr/ADR-017-intent-coder-embedded-bundle.md"
  - "crates/cli-ux/tests/packs.rs"
---

# 我在全新目录 init 后自动获得 intent-coder 模块

## 本 task 可解答

- "装完 popsicle，新项目还要单独 clone intent-coder 吗？"
- "`popsicle init` 会把 skill 装到哪？"
- "怎么更新技能包？"

## 前提与限制

适用于无仓库根 `intent-coder/` 的普通项目。popsicle 自己的开发仓库直接用根目录的 `intent-coder/`。

## 完成路径

1. `mkdir my-app && cd my-app`（空目录，无 `intent-coder/` 兄弟目录）。
2. 运行 `popsicle init`，输出写明 intent-coder 的版本；内容在 `$POPSICLE_HOME/packs/intent-coder/`，项目里没有技能文件。
3. 运行 `popsicle doctor --format json`，`pack` 有名称、版本与摘要。
4. 运行 `popsicle guide skills` 列出可用的技能。
5. 副本被改坏时运行 `popsicle pack install --built-in` 恢复。

## 可观察的成功标志

- 不用另外安装就能 `doc create` intent-coder 的技能文档。
- `popsicle pipeline next` 直接给出当前步骤的指引正文。

## Related Next Tasks

- T-CU-0001
- T-CU-0002

## Charter Compliance

- [x] frontmatter 必填字段齐全
- [x] 文件长度 ≤ 150 行
- [x] title 是完整第一人称句子
- [x] 「本 task 可解答」3 个用户原话问句
- [x] 完成路径无 if-else 分支
- [x] Related Next Tasks ≥ 1
