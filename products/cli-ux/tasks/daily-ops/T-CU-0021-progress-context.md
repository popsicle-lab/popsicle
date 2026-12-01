---
task_id: T-CU-0021
slug: progress-context
title: "我生成项目进度上下文并给 run 留进度记录"
journey_stage: daily-ops
audience: ["ai-coding-agent", "maintainer"]
task_type: 操作指南
decision_ref: PDR-008
last_updated: 2026-12-01
intent_kind: produce
involved_features: ["cli", "context", "run-notes"]
prerequisites:
  - "已 popsicle init（project.yaml 含 workspace_id）"
related_intents:
  - "collaboration.intent#CollabI10UnackedContextMarkBlocksPromotion"
related_next_tasks:
  - T-CU-0019
fact_cite:
  - "products/cli-ux/decisions/pdr/PDR-008-collaboration-multisession.md"
  - "products/cli-ux/decisions/adr/ADR-037-progress-context.md"
---

# 我生成项目进度上下文并给 run 留进度记录

## 本 task 可解答

- 项目现在交付到哪了？（替代手写 PROJECT_CONTEXT 第二节）
- 另一个会话的 run 做到哪一步、卡在哪？
- 接手过期租约前怎么读前人的进度记录？
- 哪些 issue 关闭时留下了遗留项？

## 前提与限制

**你需要先**：已 `popsicle init`（见 T-CU-0020）。

**本 task 受以下限制**：

- `docs/PROJECT_CONTEXT.md` 不再手写「现在状态」段；项目进度由 `popsicle context` 从状态库生成（D14）
- run 进度记录（`run note`）只在本机工作目录状态库（个人版）/ 服务端（团队版），不进 git

## 完成路径

1. **生成项目进度**：`popsicle context [--product <p>] [--format md|json]`——输出进行中的 run（会话、阶段、worktree、认领）、最近关闭的 issue 与一句话结论（收尾阶段文档的 `## Summary`）、未关闭遗留项（各阶段文档 `open_items`）、最近一次验收的子句数与人工项数（门禁证据）。
2. **自动简报**：`pipeline next` 在 run 第一个阶段附带这份简报。
3. **留进度记录**：`popsicle run note --run <id> "<text>"` 写入 `run_notes` 表（带会话与阶段）；`pipeline next` 与 `claim` 返回该阶段最近 5 条。
4. **收尾沉淀**：收尾阶段（`adr-close`、`living-docs`、`doc-sync`）技能检查清单包含「本 run 要长期保留的结论已写进 `products/`」。

## 可观察的成功标志

`popsicle context --format json` exit 0 且包含进行中 run 的会话与认领字段；`pipeline next` 输出含本阶段最近 5 条 run note；`PROJECT_CONTEXT.md` 无「现在状态」手写段。

形式化定义：见 `collaboration.intent#CollabI10UnackedContextMarkBlocksPromotion`（上下文核对）与 ADR-037 §Decision。

## Related Next Tasks

- **[T-CU-0019 - 同机多会话并行推进 Issue](T-CU-0019-parallel-sessions-issue.md)** —— 进度上下文是会话交接的读侧

## 反向引用

- `PDR-008-collaboration-multisession.md` § Consequences
- `ADR-037-progress-context.md`

## Charter Compliance

- [x] frontmatter 8 个必填字段齐全
- [x] 文件长度 ≤ 250 行
- [x] title 是完整人话句子
- [x] 「本 task 可解答」有 3-5 个用户原话问句
- [x] 完成路径无「如果……则……」分支
- [x] Related Next Tasks ≥ 1 个

`Decision-Ref: PDR-008`
