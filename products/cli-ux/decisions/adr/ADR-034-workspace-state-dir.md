# ADR-034 · 工作目录与 workspace_id（状态外移 ~/.popsicle/workspaces）

> **Status**: Accepted
> **Date**: 2026-12-01
> **Product**: cli-ux
> **Source-Issue**: PROJ-97（feature-arch-spec run 00000061）
> **Related RFC**: RFC-0001
> **Supersedes**: ADR-032 中「状态位于 `.popsicle/state.db`」的布局；ADR-013 中「state.db 在 `.popsicle/`」的部分
> **Related**: PDR-008 · C7=B、D10、D19、D20、D21 · 设计文档 §3.8 · 不变量 I9
> **交付 Issue**: §10-3「工作目录、阶段状态进库、ULID」（feature-delivery）

## Context

`.popsicle/` 随仓库入库：状态库、阶段状态（`runs/<id>.json`）、门禁证据、阶段文档、
观测数据全在 git 里。每个 worktree 各自一份 `state.db`，状态从开出 worktree 那一刻
分叉（§3.3）；`PROJECT_CONTEXT.md` 与 `.popsicle/` 的合并冲突是多会话常态。git 应放
随代码变化、需要评审的配置与结论；过程与协作状态属于工作目录（团队版对应服务端）。

## Decision

1. **仓库 `.popsicle/` 只留配置**：`project.yaml`（新增 `workspace_id`）+ 可选 `.popsicle/pipelines/*.yaml`。`project.yaml` 留 git 的理由：检查命令绑定当前提交的代码（PROJ-416/430 先例）。
2. **工作目录布局**（`POPSICLE_HOME` 默认 `~/.popsicle`）：

   ```text
   $POPSICLE_HOME/workspaces/<workspace_id>/
     state.db  state.db-wal  state.db-shm
     runs/<run_id>.evidence.json
     artifacts/<run_id>/
     cache/modules/intent-coder/
     roots.json
   ```

3. **解析规则**：从 cwd 向上找 `.popsicle/project.yaml` 读 `workspace_id` → 工作目录 `$POPSICLE_HOME/workspaces/<id>/`。`--project` / `POPSICLE_PROJECT` 同样只读目标检出的 `project.yaml`。找不到文件或缺 `workspace_id`：直接报错 `next: popsicle init`——**无任何退回旧 `.popsicle/state.db` 的逻辑**；不调用 git。
4. **阶段状态与 run 列进库**：`stages` 表（`run_id, name, status, completed_at, head_sha, doc_ids`）+ runs 新列（`worktree_path`、`branch`、`base_sha`、`head_sha`、`owner`、`status`）；`.popsicle/runs/*.json` 不再写。
5. **新 run 号 ULID**（D10/C5）；历史 run 号当不透明字符串原样可读。
6. **`telemetry_events` 表**（D19/C8）：`tool run telemetry` 写库，不再写 `.popsicle/telemetry/`。
7. **辅助命令**：`popsicle init --new-id`（复制仓库开新项目时只换 `workspace_id`）；`admin checkpoint`（WAL 并回 `state.db`，换机器拷贝前执行）；`project remove --purge`（删注册项与工作目录）。
8. **doctor**：输出 `workspace_id`、`state_path`；`roots.json` 同 id 下不同项目名时告警。
9. **越界检查**仍按 git diff 对比 run 的 `base_sha`，不受影响。
10. 换机器（D21）：用户自行把工作目录推到 git 再拉下；推前结束所有会话并 `admin checkpoint`。不提供升级迁移命令、不从 git 重建；astra-faber 由维护者一次性手工迁移。

## File Manifest

| Path | Change |
|---|---|
| `crates/cli-ux/src/global_config.rs` | workspace_id 解析、`roots.json`、报错路径 |
| `crates/cli-ux/src/workspace.rs` | 工作目录读写、`init --new-id`、`checkpoint`、`remove --purge`、doctor |
| `crates/storage/src/sqlite.rs` | `stages` 表、runs/issues 新列、`telemetry_events` |
| `crates/cli-ux/tests/` | 工作区解析与 golden 基线更新（§3.7） |
| `.popsicle/project.yaml` | 新增 `workspace_id` 字段 |

## Consequences

- 阶段文档、门禁证据不再进项目仓库、不随 PR 评审；决策记录照旧在阶段完成时提升到 `products/`。
- 提交信息引用的 run/doc 号只在本机工作目录可查（个人版边界，D21）。
- 同一 `workspace_id` 的所有检出/ worktree 共享同一工作目录（I9）。

## Approval

- **Status**: Accepted
- **Approved by**: PROJ-97 feature-arch-spec run 00000061 adr stage
- **Approval date**: 2026-12-01
