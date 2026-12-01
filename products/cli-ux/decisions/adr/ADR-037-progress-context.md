# ADR-037 · 进度上下文（popsicle context / run note）

> **Status**: Accepted
> **Date**: 2026-12-01
> **Product**: cli-ux
> **Source-Issue**: PROJ-97（feature-arch-spec run 00000061）
> **Related RFC**: RFC-0001
> **Related**: PDR-008 · D14、C9 · 设计文档 §5.6
> **交付 Issue**: §10-5b「进度上下文」（feature-delivery）

## Context

项目进度写在 `docs/PROJECT_CONTEXT.md` 第二节「现在状态」：按 issue 手工追加、530
行 146 处 PROJ 号、被 89+ 提交改过，多会话并行必然冲突（C9）。run 进度（某阶段做到
哪、下一步、卡点）只存在于 Agent 会话上下文里，会话结束即丢；租约过期后接手的
会话没有东西可读。

## Decision

1. **`popsicle context [--product <p>] [--format md|json]`** 从状态库生成项目进度：
   - 进行中的 run：会话、阶段、worktree、认领；
   - 最近关闭的 issue 与一句话结论（取收尾阶段文档的 `## Summary`）；
   - 未关闭遗留项（取各阶段文档的 `open_items`，已是结构化字段）；
   - 最近一次验收的子句数与人工项数（取门禁证据）。
2. **`pipeline next` 在 run 第一个阶段附带这份简报**。
3. **`popsicle run note --run <id> "<text>"`** 写 `run_notes` 表（`at, run_id, stage_id, session_id, body`）；`pipeline next` 与 `claim` 返回该阶段最近 **5 条**。
4. **收尾阶段检查清单**：`adr-close`、`living-docs`、`doc-sync` 的技能检查清单加一条「本 run 要长期保留的结论已写进 `products/`」。
5. **留在仓库的**：`PROJECT_CONTEXT.md` 的工程画像、流程教训、工程备忘与 `AGENTS.md`——关于代码本身的知识与代码一起评审。迁移时删第二节，开头写明「项目进度见 `popsicle context`」。

## File Manifest

| Path | Change |
|---|---|
| `crates/cli-ux/src/lib.rs` | `context` / `run note` 命令面 |
| `crates/storage/src/sqlite.rs` | `run_notes` 表 |
| `intent-coder/skills/{adr-writer,living-doc-author}/` | 收尾检查清单条目（交付 issue 内） |
| `docs/PROJECT_CONTEXT.md` | 删第二节、指向 `popsicle context`（astra-faber 手工迁移时） |

## Consequences

- 「现在状态」不再是 git 文件，多会话不再为它冲突；git 提交里引用的进度由命令即时生成。
- `open_items` / `## Summary` 沿用现有阶段文档约定，不新增写作要求。

## Approval

- **Status**: Accepted
- **Approved by**: PROJ-97 feature-arch-spec run 00000061 adr stage
- **Approval date**: 2026-12-01
