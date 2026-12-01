# CADR-002: popsicle 不做 Agent 宿主（取代 CADR-001）

> **Status**: Accepted
> **Date**: 2026-12-01
> **Decision Type**: Charter Amendment Decision Record (CADR)
> **Target**: `docs/CHARTER.md` — L0 Product Scope Boundaries
> **Supersedes**: CADR-001
> **Related PDR**: cli-ux/PDR-008、agent-runtime/PDR-003
> **Source**: PROJ-97（协作与多会话架构决策）、PROJ-98（去掉 agent-runtime）

---

## Context

CADR-001 为 agent-runtime（手机派活、本机 Daemon 调 Agent CLI、Chat Intake）划定了 charter 级边界。PROJ-97 的裁决 C3 去掉 agent-runtime：popsicle 管 spec 与流水线状态，Agent 由用户自己的工具运行；团队协作走团队服务端（私有仓库 `popsicle-team`，C1）。CADR-001 描述的产品已不存在，charter 的范围边界需要改写。

### 备选方案

| 方案 | 否决理由 |
|------|---------|
| 只删除 charter 的 agent-runtime 段，不写新边界 | 以后再出现「内置 Agent 执行 / Chat / 移动端」的提案时没有 L0 依据 |
| 保留 CADR-001，标注产品暂停 | 与 PDR-003 删除产品目录矛盾；不保留兼容设计 |

---

## Decision

1. charter「Product Scope Boundaries」改为：popsicle **不做 Agent 宿主**——不运行 LLM、不内置 Chat、不调起或托管 Agent CLI、不管理远程机器或移动端。
2. popsicle 的范围是 spec、流水线、门禁与协作状态（个人版本机，团队版服务端）；Agent 通过 CLI 与 HTTP API 使用它。
3. CADR-001 状态改为 Superseded。

---

## Consequences

### Charter Updates（活文档 — 引用本 CADR）

- [x] `docs/CHARTER.md` § Product Scope Boundaries 改写为本 CADR Decision 1–2。
- [x] `docs/CHARTER.md` § Charter 自指 中的首份 CADR 引用改为 CADR-001 / CADR-002 列表。

### 代码

- [x] 删除 `crates/agent-daemon`、`apps/mobile`、`products/agent-runtime`、`deploy/agent-runtime`；`crates/agent-server` 迁到 `popsicle-team` 后删除（PROJ-98）。
