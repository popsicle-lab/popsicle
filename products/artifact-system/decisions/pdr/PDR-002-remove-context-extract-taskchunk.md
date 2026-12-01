# PDR-002 · 移除上下文装配、条目抽取与 WorkItem 改名

> **Status**: Accepted
> **Date**: 2026-12-01
> **Product**: artifact-system
> **Source-Issue**: PROJ-111（doc-retro-spec run 01M8SG8K911JEGQKK59YEKE6R7）
> **Partially-Supersedes**: PDR-001（T-AS-0004、T-AS-0006 及 T-AS-0005 的条目抽取部分）、ADR-004（ContextLayer 注册接缝、extractor total 化）

## Context

`ContextLayer` 上下文装配、`extractor` 条目抽取（story / testcase / bug）与 `work_item` → `task_chunk` 改名是 0.5 迁移期为与 legacy 对账而移植的能力。popsicle 二进制从未调用它们：没有 `prompt` / `extract` 命令，状态库也没有 `work_item` 表。保留它们只剩维护成本和误导（PRODUCT 把它们列为用户入口）。

## Decision

1. 删除 intent `ContextAssemblyOrdersByRelevance`、`ExtractPreservesKind`、`RenameWorkItemToTaskChunk` 及其类型；删除 goal「ContextLayer 运行时注册且装配序确定性」；goal「guard 对任意输入全函数」只保留 guard。
2. 删除 task T-AS-0004（prompt 装配）、T-AS-0006（改名）；T-AS-0005 收窄为 guard 未知类型排错。
3. 代码删除（`crates/artifact-system/src/{context,extractor,task_chunk}.rs` 及 skill-runtime 中依赖它们的 `MemoriesLayer` 等）由后续 platform-refactor 执行。
4. artifact-system 的范围为：`Document` 往返与修订链、纯文档 guard（`has_sections`、`checklist_complete`、`upstream_approved` 注入端口）。

## Consequences

- artifact-system intent：3 个 intent 全部 verified，0 unclaimed。
- 需要上下文装配或条目抽取时，按新的需求重新走规约，而不是恢复 legacy 移植代码。

## Approval

- **Status**: Accepted
- **Approved by**: PROJ-111 doc-retro-spec run（用户授权代批）
- **Approval date**: 2026-12-01
