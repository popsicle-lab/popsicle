---
task_id: T-CU-0019
slug: parallel-sessions-issue
title: "我在同一台机器上开多个会话并行推进多个 Issue"
journey_stage: daily-ops
audience: ["ai-coding-agent", "maintainer"]
task_type: 操作指南
decision_ref: PDR-008
last_updated: 2026-12-01
intent_kind: operate
involved_features: ["cli", "session", "stage-claim", "worktree"]
prerequisites:
  - "已 popsicle init（project.yaml 含 workspace_id）"
  - "存储为行级事务（ADR-033）"
related_intents:
  - "cli-ux/collaboration#CollabI1OneActiveRunPerIssue"
  - "cli-ux/collaboration#CollabI2OneActiveClaimPerStage"
  - "cli-ux/collaboration#CollabI3ExpiredClaimIsNoClaim"
  - "cli-ux/collaboration#CollabI4StageCompleteRespectsClaim"
  - "cli-ux/collaboration#CollabI5StaleBaseBlocksPromotion"
related_next_tasks:
  - T-CU-0020
  - T-CU-0021
fact_cite:
  - "products/cli-ux/decisions/pdr/PDR-008-collaboration-multisession.md"
  - "products/cli-ux/decisions/adr/ADR-035-session-stage-claim-worktree.md"
---

# 我在同一台机器上开多个会话并行推进多个 Issue

## 本 task 可解答

- 怎么让两个 Agent 会话各推一个 Issue 不互相踩？
- `stage complete` 提示阶段被别人认领了怎么办？
- 怎么给 Issue 开一个独立 worktree？
- 认领租约多久过期？怎么释放？

## 前提与限制

**你需要先**：

- 已 `popsicle init`，`.popsicle/project.yaml` 含 `workspace_id`（见 T-CU-0020）
- 每个会话一个终端 / worktree；状态库为行级事务（ADR-033）

**本 task 受以下限制**：

- 同一 issue 至多一个活跃 run（I1）
- 认领租约默认 TTL 30 分钟（`project.yaml` 可配）；会话心跳 5 分钟
- 无会话的 CLI 调用只在目标阶段**无有效认领**时允许 `stage complete`
- 个人版只支持一台机器；多人多机器走团队服务端（ADR-039）

## 完成路径

1. **开独立工作区**：`popsicle issue start PROJ-12 --worktree [--path <dir>]`——默认建 `../<repo>.wt/PROJ-12`、分支 `idd/PROJ-12`，run 记录 `worktree_path`、`branch`、`base_sha` 并写入 `roots.json`。
2. **声明会话身份**：`popsicle session start [--label <名>]`，或设置环境变量 `POPSICLE_SESSION`；带会话的命令自动续心跳。
3. **认领阶段**：`popsicle pipeline claim --run <run_id> --stage <stage>` 获得当前阶段租约（默认 30 分钟，`workflow.claim_ttl_minutes` 可改，带会话的命令续租）；`pipeline next` 输出 `claimed_by` 与 `lease_expires_at`。
4. **推进并释放**：`popsicle pipeline stage complete <stage> --run <run_id>` 只在无有效认领、或认领属于当前会话时成功；`pipeline release --run <run_id> --stage <stage>` 主动释放，`session end` 释放该会话的全部认领。
5. **收尾**：`popsicle issue close <KEY>` 提示 `git worktree remove`；`doctor` 发现 worktree 路径不存在时提示 `git worktree prune`。

## 流程示意

```mermaid
flowchart TD
  s1["issue start --worktree"] --> s2["session start / POPSICLE_SESSION"]
  s2 --> s3["pipeline claim（租约 30min）"]
  s3 --> s4["stage complete（认本校验）"]
  s4 --> s5["pipeline release / issue close"]
  s5 --> ok["git worktree remove 提示"]
```

## 可观察的成功标志

同一台机器上 N 个会话各推进一个 Issue：号不撞、状态一致、`pipeline next` 显示各自认领；被他人认领的阶段对当前会话拒绝完成并给出 `next`。

形式化定义：见 `collaboration.intent#CollabI2OneActiveClaimPerStage`、`CollabI4StageCompleteRespectsClaim`。

## Related Next Tasks

- **[T-CU-0020 - 状态移到本机工作目录（workspace_id）](../onboarding/T-CU-0020-workspace-state-dir.md)** —— 多会话共享同一份状态的前提
- **[T-CU-0021 - 生成项目进度上下文（popsicle context / run note）](T-CU-0021-progress-context.md)** —— 跨会话交接时读进度

## 反向引用

- `PDR-008-collaboration-multisession.md` § Consequences
- `ADR-035-session-stage-claim-worktree.md`

## Charter Compliance

- [x] frontmatter 8 个必填字段齐全
- [x] 文件长度 ≤ 250 行
- [x] title 是完整人话句子
- [x] 「本 task 可解答」有 3-5 个用户原话问句
- [x] 完成路径无「如果……则……」分支
- [x] Related Next Tasks ≥ 1 个

`Decision-Ref: PDR-008`
