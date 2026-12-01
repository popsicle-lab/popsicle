---
task_id: T-AS-0005
slug: guard-unknown-type
title: "我 doc check 报 guard 未知类型时怎么排查"
journey_stage: troubleshooting
audience: ["ai-coding-agent"]
task_type: 排错指南
decision_ref: PDR-002
last_updated: 2026-12-01
intent_kind: diagnose
involved_features: ["guard-doc-checks"]
prerequisites:
  - "doc check 返回 guard 错误"
limits:
  - "本 task 覆盖 guard 未知类型容错；不含 upstream 判定（属 skill-runtime 注入）"
related_intents:
  - "artifact-system/invariants#EvaluateGuard"
related_next_tasks:
  - T-AS-0003
fact_cite:
  - "crates/artifact-system/src/guard.rs（check_guard）"
---

# 我 doc check 报 guard 未知类型时怎么排查

## 本 task 可解答

- "guard 收到不认识的类型会 panic 还是明确报错？"
- "skill.yaml 里的 guard 写错了，doc check 会怎样？"
- "哪些 guard 类型是认识的？"

## 前提与限制

**你需要先**：`popsicle doc check <doc_id>` 返回 guard 相关错误。

**本 task 受以下限制**：覆盖 guard 未知类型容错（`EvaluateGuard`）；`upstream_approved` 判定属 skill-runtime 注入。

## 完成路径

1. **核对 guard 名**：认识的类型只有 `has_sections`、`checklist_complete`、`upstream_approved`；多个 guard 用 `;` 连接。
2. **未知类型明确报错**：`check_guard` 收到其他字符串返回 `InvalidSkillDef`，不会 panic；按错误提示改 skill.yaml 的 `guard:`。
3. **改完重跑** `popsicle doc check <doc_id>`。

## 可观察的成功标志

未知 guard 类型得到 `InvalidSkillDef` 错误而不是崩溃；改正后 `doc check` 给出通过或具体缺失项。

形式化定义：见 [`invariants.intent#EvaluateGuard`](../../intents/invariants.intent)（受 `safety UnknownGuardIsInvalid` 守护）。

## Related Next Tasks

- **[T-AS-0003 - doc check 校验章节与 checklist](../daily-ops/T-AS-0003-doc-check-guard.md)** —— 已知 guard 的具体判定

## Charter Compliance

- [x] frontmatter 必填字段齐全
- [x] 文件长度 ≤ 150 行
- [x] title 是完整第一人称句子
- [x] 「本 task 可解答」3 个用户原话问句
- [x] Related Next Tasks ≥ 1
