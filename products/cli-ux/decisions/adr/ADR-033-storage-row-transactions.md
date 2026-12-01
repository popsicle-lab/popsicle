# ADR-033 · 存储改为行级事务（去 StateSnapshot 整份读写）

> **Status**: Accepted
> **Date**: 2026-12-01
> **Product**: cli-ux
> **Source-Issue**: PROJ-97（feature-arch-spec run 00000061）
> **Related RFC**: RFC-0001（`products/cli-ux/proposals/proposed/RFC-0001-collaboration-multisession.md`）
> **Related**: PDR-008 · 设计文档 §3.1、§5.1-1 · 不变量 I1、I8
> **交付 Issue**: §10-2「存储改为行级事务」（feature-delivery）

## Context

`crates/storage/src/sqlite.rs` 的 `StateSnapshot` 在打开工作区时整份读入内存，`save()`
在一个事务里 `DELETE FROM` 全部表再整份写回；无 `journal_mode=WAL`、无 `busy_timeout`。
两个会话各自读入、各自修改、各自保存，后保存方抹掉先保存方新建的 issue/run/doc，
计数器也会发出重复的号——单机多会话就已不安全（设计文档 §3.1）。这是所有协作
能力的前置：工作目录共享（ADR-034）会让多个检出/会话写同一个 SQLite 文件。

## Decision

1. **去掉 `StateSnapshot` 整份 load/save**：每个操作一个事务；写操作 `BEGIN IMMEDIATE`。
2. `journal_mode=WAL`、`busy_timeout=5000ms`。
3. **计数器在事务内原子自增**（`next_issue_num`/`next_run_num`/`next_doc_num`）：先 `UPDATE ... = ... + 1 RETURNING` 再读值，同一事务内完成。
4. **多进程并发测试**：N 个进程同时 `issue create`，得到 N 个不同的号、一条不丢（I8）。
5. 锁语义不变：一个 issue 至多一个活跃 run（I1），锁粒度仍是 issue。

## File Manifest

| Path | Change |
|---|---|
| `crates/storage/src/sqlite.rs` | 行级事务、WAL、busy_timeout、原子计数器 |
| `crates/cli-ux/tests/` | 多进程并发测试（N×issue create） |
| `products/cli-ux/intents/collaboration.intent` | `CollabI1` / `CollabI8`（intent-spec 阶段） |

## Consequences

- 后续所有表（ADR-034/035/036/037/039 的 `stages`、`sessions`、`stage_claims`、`product_pins`、`activity`、`run_notes`、`telemetry_events`、`reservations`、`resource_claims`、`context_marks`）都按行级事务读写。
- 多 worktree/多会话同写一库成为多进程并发场景，由本 ADR 的 WAL + busy_timeout 承载。

## Approval

- **Status**: Accepted
- **Approved by**: PROJ-97 feature-arch-spec run 00000061 adr stage（delegate-dangerous 代批）
- **Approval date**: 2026-12-01
