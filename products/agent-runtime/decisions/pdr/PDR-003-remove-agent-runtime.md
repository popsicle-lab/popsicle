# PDR-003: 去掉 agent-runtime（移动端 / daemon / agent-server 迁出）

> **Status**: Accepted
> **Date**: 2026-12-01
> **Target Product**: `agent-runtime`
> **Decision Type**: Product Decision Record (PDR)
> **Source**: PROJ-97（cli-ux feature-arch-spec；跨 product 裁决 C1 / C3）
> **Supersedes**: PDR-001、PDR-002、ADR-001（本产品全部既有决策）
> **Related**: cli-ux/PDR-008、cli-ux/ADR-038、cli-ux/ADR-039

---

## Decision Context

协作与多会话合并设计（`POPSICLE_COLLABORATION_MULTISESSION.md` §4 裁决）：

- **C3（已定 2026-11-30）**：简报非目标「不做 Agent 宿主 / Chat / 移动端」与仓库里已有的 agent-runtime 冲突——裁决为**去掉 agent-runtime**。
- **C1（已定 2026-11-30）**：团队服务端从 `agent-server` 的 axum + PostgreSQL 骨架起步，迁到私有仓库 `popsicle-team`；公开仓库只留 API 规格、一致性测试与个人版 daemon。

## Decision

1. 公开仓库删除 `crates/agent-daemon`、`apps/mobile`、`products/agent-runtime`（由后续 Issue 2b `platform-refactor` 执行；本 PDR 只落决策与状态头）。
2. `crates/agent-server` 完整拷贝到私有仓库 `popsicle-team` 作团队服务端骨架，随后从公开仓库删除；私有仓库侧去掉派活、Chat、移动端审批，保留 axum + PostgreSQL 骨架。
3. 桌面端与 agent-runtime 相关的命令（`dispatch_issue_remote`、`daemon_*`、`cursor_agent_*`、`agent_runtime_*`、`get_remote_run_mirror`）不做 HTTP 替代，随 Tauri 一起删除（ADR-038）。
4. 本产品既有决策 PDR-001、PDR-002、ADR-001 状态改为 `Superseded`，`Superseded-By: PDR-003`。

## Consequences

- [ ] 后续 Issue 2b：删除 `crates/agent-daemon`、`apps/mobile`、`products/agent-runtime/`
- [ ] 后续 Issue 2b：`crates/agent-server` 拷入 `popsicle-team` 后从公开仓库删除
- [ ] 后续 Issue 7（Web UI/删 Tauri）：删除上述 IPC 命令，不提供 HTTP 替代

## Approval

- **Status**: Accepted（C1/C3 已于 2026-11-30 由维护者定案；本文件为落档）
- **Approved by**: PROJ-97 feature-arch-spec run 00000061
