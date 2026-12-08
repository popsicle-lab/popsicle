---
task_id: T-CU-0026
slug: stage-complete-landed-artifacts
title: "我完成 prd / rfc / adr 阶段时，引擎核对产物已落到 products/"
journey_stage: daily-ops
audience: ["ai-coding-agent", "maintainer"]
task_type: 操作指南
decision_ref: PDR-014
last_updated: 2026-12-08
last_verified: 2026-12-08
intent_kind: validate
involved_features: ["pipeline", "stage", "skill.yaml", "intent-coder"]
prerequisites:
  - "已有 pipeline run，当前阶段的技能在 skill.yaml 里给产物声明了 lands_at"
limits:
  - "只核对文件是本 run 新增或改动的，不评判内容"
  - "run 没有 git 基线时只核对匹配的文件存在"
related_intents:
  - "cli-ux/acceptance#StageCompleteRequiresLandedArtifacts"
related_next_tasks:
  - T-CU-0004
fact_cite:
  - "products/cli-ux/decisions/pdr/PDR-014-stage-completion-machine-checkable.md"
---

# 我完成 prd / rfc / adr 阶段时，引擎核对产物已落到 products/

## 本 task 可解答

- "stage complete 报 landing 是什么意思，要补什么？"
- "阶段文档写完了，RFC / PDR / ADR 还要放到哪里？"
- "怎么在开工前就知道这个阶段必须交哪些文件？"

## 前提与限制

阶段文档（`popsicle doc create` 写到工作目录 `artifacts/<run>/` 的那份）只是流水线记录。prd-writer 的 PDR、rfc-writer 的 RFC、
adr-writer 的 ADR 必须落进仓库的 `products/<产品>/`（仓库级决策落 `docs/decisions/`）。引擎只核对「有匹配路径的文件、且是本 run
写的」，不判断内容好坏。

## 完成路径

1. `popsicle pipeline next --run <run>`：技能的模板清单里，带 `lands_at` 的产物就是本阶段的必交物，`lands_at` 是允许的路径模式。
2. 把产物写到匹配的路径（新建或修改都算），例如 `products/cli-ux/decisions/pdr/PDR-014-….md`。
3. `popsicle doc check <doc>`，再 `popsicle pipeline stage complete <stage> --run <run>`。
4. 被拒时错误以 `landing:<stage>:` 开头，写明技能、产物与路径模式；把文件补到那里后重跑 `stage complete`。
   不要改 `skill.yaml` 或拿旧文件凑数：旧文件不是本 run 改动的，照样不通过。

## 可观察的成功标志

- 产物已落盘时 `stage complete` 返回 `status: ok`，阶段推进。
- 只写了阶段文档、没落盘时 `stage complete` 失败，错误以 `landing:` 开头且指出缺的路径模式。

形式化定义：[`acceptance.intent#StageCompleteRequiresLandedArtifacts`](../../intents/acceptance.intent)。

## Related Next Tasks

- **[T-CU-0004 - 查询 pipeline 状态并推进 stage](T-CU-0004-pipeline-stage-advance.md)**

## Charter Compliance

- [x] frontmatter 必填字段齐全
- [x] 文件长度 ≤ 150 行
- [x] title 是完整第一人称句子
- [x] 「本 task 可解答」3 个用户原话问句
- [x] Related Next Tasks ≥ 1
