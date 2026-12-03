# PDR-008: 协作与多会话（个人版开源 / 团队版商业）

> **Status**: Accepted
> **Partially-Superseded-By**: PDR-013（Decision 4 中团队服务端的形态；本机门禁可信，CI 证据不做）
> **Date**: 2026-12-01
> **Target Product**: `cli-ux`
> **Decision Type**: Product Decision Record (PDR)
> **Source**: PROJ-97（run 00000061，feature-arch-spec · prd 阶段）
> **Related ADRs**: ADR-033、ADR-034、ADR-035、ADR-036、ADR-037、ADR-038、ADR-039
> **Related PDRs**: agent-runtime/PDR-003（去掉 agent-runtime，C3/C1）
> **Input**: `POPSICLE_COLLABORATION_MULTISESSION.md`（D1–D21、C1–C9、§9 开放问题裁决）

---

## Decision Context

### 触发因素

- 单机多会话就已不安全：`StateSnapshot` 整份 load/save，两个会话后保存者覆盖先保存者（设计文档 §3.1）。
- `.popsicle/` 随仓库入库，每个 worktree 状态各自分叉（§3.3）。
- 多人多机器是路线内需求（D16）；团队服务端与上下文层四阶段全部做（D17）。

### 多角色辩论摘要

需求与设计已在 PROJ-97 issue 描述与合并设计文档中收敛（arch-debate 阶段记录 C1–C9 裁决）。**未经 product-debate**（用户访谈要点已由合并设计文档 §0 一页结论承载）。

### 备选方案

| 方案 | 提案者 | 否决理由 |
|------|--------|---------|
| 状态位置 A（git common dir 旁） | 简报 | C7 已定 B：`~/.popsicle/workspaces/<workspace_id>/` |
| 单仓库 `ee/` 商业版 | 开放问题 7 | 默认双仓库（D2），单仓 `ee/` 增加边界泄漏风险 |
| run/issue 文本快照入分支、从 git 重建（D12） | 服务端设计 | **不采纳**：文件全部在工作目录，个人版单机，团队版以服务端为准，无需从 git 重建 |
| 保留 Tauri 作可选外壳 | 简报 D4 | 改为删除（D18/C2），DMG 只分发 CLI |

---

## Decision

1. **开源与商业按个人 / 团队划分**（D1–D3、D9）：个人版 = MIT 开源的完整单机多会话产品，不限制并行 run 数；双仓库 `popsicle`（公开）+ `popsicle-team`（私有，按版本依赖公开 crate，公开 crate 发 crates.io）；一套 HTTP API（OpenAPI v1）两种实现，API 规格与一致性测试放公开仓库；第一个外部 PR 之前引入 CLA；补根目录 `LICENSE`。
2. **数据分层**（D5、D20、C7=B）：git 放配置与结论（`project.yaml` 含 `workspace_id`、可选定制流水线、`products/`）；过程与协作状态放 `$POPSICLE_HOME/workspaces/<workspace_id>/`（个人版）/ 服务端（团队版）。
3. **进度上下文归 popsicle**（D14、C9）：`PROJECT_CONTEXT.md` 的「现在状态」不再手写，由 `popsicle context` 从状态库生成；工程画像、流程教训、工程备忘留在仓库。
4. **个人版边界**（D16、D17、D21）：个人版只支持一台机器；不提供升级迁移命令、不从 git 重建、不做向前兼容、不留兼容代码；astra-faber 由维护者在 P1 交付后一次性手工迁移。四个阶段（会话层 → HTTP API → Web UI → 团队服务端 + 上下文层）全部在路线内。
5. **身份模型**（§9-12）：令牌属于人，会话标识区分 Agent。
6. **§9 开放问题裁决**：写入范围冲突默认警告（可配置拒绝）；团队专属页面放公开仓库按 `capabilities` 隐藏，计费与管理后台放私有；`pinned_sha` 晋升阶段完成时自动更新并留 `product pin` 兜底；认领 TTL 30 分钟、心跳 5 分钟、无会话调用在无有效认领时可完成阶段；问题 11（上下文核对 PR 评论）留到上下文层第 3 步再定。

---

## Consequences

### Task File Updates (required by this PDR)

#### 新增 Tasks

- [x] `products/cli-ux/tasks/daily-ops/T-CU-0019-parallel-sessions-issue.md`
- [x] `products/cli-ux/tasks/onboarding/T-CU-0020-workspace-state-dir.md`
- [x] `products/cli-ux/tasks/daily-ops/T-CU-0021-progress-context.md`

#### 修改 / 删除 Tasks

- [x] —— 本次无修改、无删除

### PRODUCT.md Top-Level Updates

- [x] `products/cli-ux/PRODUCT.md` § Tasks Catalog — daily-ops +2、onboarding +1
- [x] § Intents Catalog — 新增 `collaboration.intent` 关联
- [x] § Committed Roadmap — 新增 PDR-008 行

### Intent Updates

- [x] `products/cli-ux/intents/collaboration.intent` 新增 block：`CollabI1..CollabI11`（种子在 run artifact `collaboration-seed.intent`；**由 intent-spec 阶段收紧后合并**）
- `docs/invariants/*.intent`（全局）：无影响，无需 CADR

### Cross-Product

- [x] `products/agent-runtime/decisions/pdr/PDR-003-remove-agent-runtime.md`：去掉 agent-runtime（C3/C1）；PDR-001/PDR-002/ADR-001 标 Superseded

### Code Updates (informational)

后续交付 issue（§10）：存储行级事务 → 工作目录/ULID → 会话认领/worktree → 写入范围与晋升 → 进度上下文 → HTTP API → Web UI/删 Tauri → 团队服务端 → 上下文层三步。

### Risk Side-Effects

| Risk | 触发条件 | 缓解 |
|------|---------|------|
| 状态外移破坏现有 dogfood | P1 落地 | astra-faber 维护者手工迁移一次；无兼容路径 |
| run/doc 号只能在单机查 | 提交信息引用编号 | 团队版由服务端权威解决 |

---

## Intent Impact

| Intent 层 | 修改类型 | 涉及 block | 关联 Task |
|-----------|---------|-----------|----------|
| `intents/collaboration.intent` | 新增 | `CollabI1OneActiveRunPerIssue`、`CollabI2OneActiveClaimPerStage`、`CollabI3ExpiredClaimIsNoClaim`、`CollabI4StageCompleteRespectsClaim`、`CollabI5StaleBaseBlocksPromotion` | T-CU-0019 |
| `intents/collaboration.intent` | 新增 | `CollabI8ConcurrentIssueCreateDistinct`、`CollabI9WorkspaceStateOutsideRepo` | T-CU-0020 |
| `intents/collaboration.intent` | 新增 | `CollabI10UnackedContextMarkBlocksPromotion` | T-CU-0021 |
| `intents/collaboration.intent` | 新增 | `CollabI6LocalApiRejectsBadAuth`、`CollabI7DeliveryKeepsIntents`、`CollabI11CiEvidenceMatchesHeadSha` | ——（跨 task） |

## Validation Plan

- `intent-validate path=products/cli-ux/intents`（intent-check 阶段）exit 0
- 交付验收：同机 4 worktree / 4 会话并行推 4 个 Issue，号不撞、状态一致、合并请求无 `.popsicle/` 冲突

## Approval

- **Status**: Accepted（prd 阶段代批，ADR-033..039 同 run 落地）
- **Approved by**: PROJ-97 feature-arch-spec run 00000061

## References

- PRD overview: run 00000061 `doc-239`（prd-writer）
- Intent 种子: `.popsicle/artifacts/00000061-*/collaboration-seed.intent`
- 设计输入: `POPSICLE_COLLABORATION_MULTISESSION.md`、`POPSICLE_COLLABORATION_PLAN.md`
