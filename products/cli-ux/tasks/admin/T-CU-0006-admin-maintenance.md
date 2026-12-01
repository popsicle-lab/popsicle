---
task_id: T-CU-0006
slug: admin-maintenance
title: "我执行低频 admin 维护命令"
journey_stage: admin
audience: ["maintainer"]
task_type: 管理指南
decision_ref: PDR-001
last_updated: 2026-12-01
last_verified: ~
intent_kind: operate
involved_features: ["admin", "sync-intent-coder", "sync-project-config", "relocate-workspace", "purge-legacy-workspace"]
prerequisites:
  - "维护者明确进入 admin 子树"
limits:
  - "维护命令不出现在顶层命令树"
related_intents:
  - "acceptance.intent#AdminCommandsAreExplicit"
related_next_tasks:
  - T-CU-0007
fact_cite:
  - "docs/baseline/2026-06-08/api-contracts.md § admin"
  - "products/cli-ux/decisions/adr/ADR-033-storage-row-transactions.md"
---

# 我执行低频 admin 维护命令

## 本 task 可解答

- "sync-intent-coder 是顶层命令吗？"
- "admin 下有哪些维护命令？"
- "低频维护命令如何避免误触？"

## 前提与限制

你是维护者。`sync-intent-coder`、`sync-project-config`、`relocate-workspace`、`purge-legacy-workspace` 不属于日常 IDD 主路径。

## 完成路径

1. 运行 `popsicle admin --help`。
2. 看到维护命令都在 `admin` 子树下。
3. 运行前 CLI 展示目标 workspace 与影响范围。
4. 执行后 CLI 返回结构化结果。

## 可观察的成功标志

低频维护动作必须显式进入 `admin` 子树，顶层命令树不暴露任何维护命令。

## Related Next Tasks

- T-CU-0007

## Charter Compliance

- [x] frontmatter 必填字段齐全
- [x] 文件长度 ≤ 150 行
- [x] title 是完整第一人称句子
- [x] 「本 task 可解答」3 个用户原话问句
- [x] 完成路径无 if-else 分支
- [x] Related Next Tasks ≥ 1
