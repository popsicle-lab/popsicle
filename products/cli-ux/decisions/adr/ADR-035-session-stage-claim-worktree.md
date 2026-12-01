# ADR-035 · 会话、阶段认领与 worktree

> **Status**: Accepted
> **Date**: 2026-12-01
> **Product**: cli-ux
> **Source-Issue**: PROJ-97（feature-arch-spec run 00000061）
> **Related RFC**: RFC-0001
> **Related**: PDR-008 · 设计文档 §5.1-5/6/7、§7、§9-2 · 不变量 I1–I4
> **交付 Issue**: §10-4「worktree、会话与认领」（feature-delivery）

## Context

状态只有一份（ADR-034）之后，需要知道「谁在做哪个阶段」：多个 Agent 会话并行时，
阶段完成权要能被认领与释放，代码修改要隔离在各自的 worktree。现状没有会话身份、
没有认领、不识别 git worktree（§3.3）。

## Decision

1. **会话**：`popsicle session start [--label <名>]` / `list` / `end`；环境变量 `POPSICLE_SESSION`；带会话的命令自动续心跳（心跳间隔 5 分钟）。表 `sessions(id, label, owner, pid, host, started_at, last_seen_at, ended_at)`。
2. **阶段认领（租约）**：`popsicle pipeline claim` / `release`；租约 TTL 默认 30 分钟，`project.yaml` 可配。表 `stage_claims(run_id, stage_id, session_id, claimed_at, expires_at, released_at)`。
3. **`pipeline next`** 输出 `claimed_by`、`lease_expires_at`。
4. **`stage complete` 只在无有效认领、或认领属于当前会话时成功**（I4）；过期认领等同无认领（I3）；同一 `(run, stage)` 至多一条有效认领（I2）。**无会话的 CLI 调用在该阶段无有效认领时允许完成**（§9-2 裁决）。
5. **worktree**：`issue start <KEY> --worktree [--path <dir>]` 建 worktree（默认 `../<repo>.wt/<KEY>`）与分支 `idd/<KEY>`，run 记录 `worktree_path`、`branch`、`base_sha` 并写入 `roots.json`；astra-faber 设计稿 `tools/wt/` 脚本由本命令取代。
6. **清理**：`issue close` 提示 `git worktree remove`；doctor 发现 `roots.json` 中路径不存在时提示 `git worktree prune`。
7. **活动流**：`activity` 表（`at, actor, issue_key, run_id, stage_id, action, payload`），actor = 会话（令牌属于人、会话标识区分 Agent，§9-12）。

## File Manifest

| Path | Change |
|---|---|
| `crates/cli-ux/src/lib.rs` | `session` / `pipeline claim`/`release` / `issue start --worktree` 命令面 |
| `crates/skill-runtime/` | run 启动、阶段完成前的认领校验 |
| `crates/storage/src/sqlite.rs` | `sessions` / `stage_claims` / `activity` 表 |
| `products/cli-ux/intents/collaboration.intent` | `CollabI2`/`CollabI3`/`CollabI4` |

## Consequences

- 会话持有租约推进阶段；租约过期后另一会话可 claim 接手（配合 `run note`，ADR-037）。
- `stage complete` 的认领校验先于既有门禁执行。

## Approval

- **Status**: Accepted
- **Approved by**: PROJ-97 feature-arch-spec run 00000061 adr stage
- **Approval date**: 2026-12-01
