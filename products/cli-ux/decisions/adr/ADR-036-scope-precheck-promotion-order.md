# ADR-036 · 写入范围预检与晋升顺序（product pinned_sha）

> **Status**: Accepted
> **Date**: 2026-12-01
> **Product**: cli-ux
> **Source-Issue**: PROJ-97（feature-arch-spec run 00000061）
> **Related RFC**: RFC-0001
> **Related**: PDR-008 · D6、C6 · 设计文档 §5.1-8/9、§9-3/4 · 不变量 I5
> **交付 Issue**: §10-5「写入范围预检、晋升顺序、观测数据入库」（feature-delivery）

## Context

同一 product 的多个 run 并行时，写同一批 task/路径会互相覆盖；晋升类阶段
（living-docs、cutover 等）把结论写进 `products/`，落后主干的 run 会先 merge 进
过期结论。issue 现在没有写入路径字段；没有 product 级基线。

## Decision

1. **写入范围声明**：`issue create --scope <glob,...>` → `issues.scope`（JSON 数组）。
2. **`issue start` 预检**：检查与其他活跃 run 的 task 重叠（`issue_tasks`）与 scope glob 重叠；**默认警告**（§9-4 裁决），`project.yaml` 可配置为拒绝。
3. **product 级 `pinned_sha`**：`product_pins(product_id, pinned_sha, updated_at, updated_by_run)` 表。
4. **晋升类阶段用声明而非硬编码**：pipeline yaml 的 stage 新增字段 `promotes: true`；引擎不硬编码阶段名。bundled pipeline 标记：
   - `living-docs`、`cutover`、`doc-sync`、`adr-close`；
   - 没有这些阶段的 pipeline 标记最后一个阶段：`feature-spec`/`migration-slice-spec` 的 `intent-check`、`arch-decision` 的 `adr`、`fix-regression` 的 `verify`、`doc-sync-weekly` 的 `health-sync`。
5. **自动 pin**：晋升类阶段完成时自动把该 product 的 `pinned_sha` 记为 run 的 `head_sha`（§9-3 裁决）；另留手动命令 `popsicle product pin` 兜底。
6. **落后拦截（I5）**：run 的 `base_sha` 不是 `pinned_sha` 的后代（落后）且当前阶段 `promotes` 时，`pipeline next` 返回 `rebase_required`；rebase 并重跑 `intent-validate` 前该阶段不能完成。
7. 同一 product 的晋升串行（D6）；ADR 只追加，修订用 `Supersedes:`。

## File Manifest

| Path | Change |
|---|---|
| `crates/storage/src/sqlite.rs` | `issues.scope` 列、`product_pins` 表 |
| `crates/skill-runtime/` | `promotes` 字段解析、`rebase_required`、自动 pin |
| `intent-coder/pipelines/*.yaml` | bundled pipeline 标记 `promotes`（交付 issue 内） |
| `crates/cli-ux/src/lib.rs` | `issue create --scope`、`product pin` 命令 |
| `products/cli-ux/intents/collaboration.intent` | `CollabI5` |

## Consequences

- 写入冲突先警告不阻塞；升级为拒绝是 project.yaml 一行配置。
- `promotes` 是 pipeline 作者声明的元数据；新增晋升类阶段不需要改引擎。

## Approval

- **Status**: Accepted
- **Approved by**: PROJ-97 feature-arch-spec run 00000061 adr stage
- **Approval date**: 2026-12-01
