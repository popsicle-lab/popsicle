# ADR-039 · 团队模式：编号权威、CI 证据与上下文层

> **Status**: Accepted
> **Partially-Superseded-By**: ADR-042（Decision 1、2、5–7：团队模式改为客户端引擎 + 远程状态库，本机门禁可信）
> **Date**: 2026-12-01
> **Product**: cli-ux
> **Source-Issue**: PROJ-97（feature-arch-spec run 00000061）
> **Related RFC**: RFC-0001
> **Related**: PDR-008 · D7、D11、D13、D15、D17、C4 · 设计文档 §5.4/5.5 · 不变量 I10、I11
> **交付 Issue**: §10-8「团队服务端」（popsicle-team 仓库）、§10-9..11「上下文层三步」（feature-arch-spec → feature-delivery）

## Context

多人多机器下编号会撞、`state.db` 合并不了；本机跑的门禁结果无法向队友证明；
别人改了某 run 依赖的 intent 或决策时该 run 无感知。团队服务端在私有仓库
`popsicle-team`（C1：从 `agent-server` 的 axum + PostgreSQL 骨架起步）。

## Decision

1. **编号权威（D11）**：issue 号、文档号、ADR/PDR/RFC 编号由「编号权威」分配——个人版 = 共享状态库，团队版 = 服务端。写作技能在 `doc create` 时预留决策编号（`reservations` 表），run 取消时释放。
2. **CI 证据（D7/C4，I11）**：个人版本机门禁可信；团队版以 CI 上报为硬证据——服务端记录 CI check id 与提交 SHA，**只核对其等于 run 的 `head_sha`**（`ci_evidence` 表），本机检查仅作提示。顺序约束：astra-faber 构建机 CI（同一套 Dagger 函数 `unit`/`contract`/`accept`/`spec`）须先于团队服务端就位。
3. **影响范围声明与过期检测（D13/D17，I10）三步走**：
   - 第 1 步 intent 粒度：读集合来自 task `related_intents`、写集合来自 `intent diff`（`resource_claims` 表）；主干变更命中读集合 → `context_marks` 标记「上下文已变」，`pipeline next` 先插 `context-recheck`，未核对前晋升类阶段不能完成。个人版也实现本步（主干变更来自本机 `git fetch`）。
   - 第 2 步决策条款粒度：`decision:` 资源纳入声明与检测；`popsicle context` 简报含相关条款变更。
   - 第 3 步推断实际范围：`stage complete` 用实际 diff 反推范围、补漏报；写写冲突升级；§9-11「服务端发 PR 评论」留到本步再定。
4. **晋升队列**：同一 product 同时最多一个打开的晋升 PR。
5. **git 同步**：服务端持只读克隆，每分钟 `git fetch --prune`（开发机不开入站端口）。
6. **不可达直接报错**（D15）：不做离线排队再同步；`popsicle doctor` 检查连通性并给出建立 SSH 隧道的命令。
7. **部署**：开发 ECS 独立 compose 项目 + 独立 PostgreSQL + 每日备份；运维网关后只绑 `127.0.0.1`，SSH 端口转发接入；每人一个令牌（`POPSICLE_TOKEN`），Agent 用所属人令牌并带会话标识。

## File Manifest

| Path | Change |
|---|---|
| `popsicle-team`（私有仓库） | 团队服务端：users、`ci_evidence`、编号权威、晋升队列、git 只读克隆 |
| `crates/storage/src/sqlite.rs` | `reservations` / `resource_claims` / `context_marks` 表（个人版第 1 步） |
| `crates/cli-ux/src/` | `context-recheck` 步骤、doctor 连通性 |
| `crates/api-spec/` | P5 端点：`/v1/reservations`、`/v1/runs/{id}/claims`、`/v1/runs/{id}/context-marks` |
| `products/cli-ux/intents/collaboration.intent` | `CollabI10`、`CollabI11` |

## Consequences

- 个人版上下文层第 1 步即可用，不依赖服务端。
- 团队版客户端在服务端不可达时 fail-closed（报错 + next），与 D15 一致。

## Approval

- **Status**: Accepted
- **Approved by**: PROJ-97 feature-arch-spec run 00000061 adr stage
- **Approval date**: 2026-12-01
