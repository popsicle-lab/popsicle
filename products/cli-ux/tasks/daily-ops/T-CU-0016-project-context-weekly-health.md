---
task_id: T-CU-0016
slug: project-context-weekly-health
title: "工程画像（PROJECT_CONTEXT）与 weekly 健康巡检"
journey_stage: daily-ops
audience: ["ai-coding-agent", "maintainer"]
task_type: 操作指南
decision_ref: ADR-026
last_updated: 2026-12-02
last_verified: 2026-06-23
intent_kind: produce
involved_features: ["pipeline", "project_context"]
prerequisites:
  - "已 popsicle init"
related_intents:
  - "cli-ux/acceptance#WeeklyHealthCheckPipeline"
  - "cli-ux/acceptance#AgentContextIncludesProjectContext"
related_next_tasks: []
fact_cite:
  - "products/cli-ux/decisions/pdr/PDR-006-project-context-and-weekly-health.md"
  - "products/cli-ux/decisions/adr/ADR-026-project-context-weekly-health.md"
---

# 工程画像（PROJECT_CONTEXT）与 weekly 健康巡检

## 本 task 可解答

- 工程画像保存在哪里？由谁维护？
- weekly 活文档巡检怎么跑？
- `issue start` 会不会注入 PROJECT_CONTEXT？

## 工程画像（单一源）

权威文件：**`docs/PROJECT_CONTEXT.md`**（git 追踪）。

- **§工程画像**：Tech Stack、crate 布局、DevOps、约束 —— 直接在仓库里编辑（PDR-009 去掉了网页设置里的编辑器）。
- **进度**：由 `popsicle context` 从状态库生成，不写进本文件。

## 注入 agent 上下文

`workflow.inject_on_run: true` 时，`issue start` / `doc create` 的 `agent_context` 含 §工程画像（截断 4KB）。

## Weekly 巡检

```bash
popsicle issue create --type technical --product cli-ux \
  --pipeline doc-sync-weekly \
  --title "Weekly 活文档健康巡检" --format json
popsicle issue start <KEY> --format json
popsicle pipeline next --run <run_id>
# doc create living-doc-author --target tasks-index,product-context
popsicle doc check <doc_id>
popsicle pipeline stage complete health-sync --run <run_id>
popsicle issue close <KEY>
```

外部 cron 可每周调用上述流程。

## slice-delivery living-docs

仅 `--target implementation-status,architecture-manifest,product-header`。**不含** tasks-index / product-context。

## 验证

```bash
docs/baseline/2026-06-23/cli-ux-weekly-health/run-all.sh
make check
```
