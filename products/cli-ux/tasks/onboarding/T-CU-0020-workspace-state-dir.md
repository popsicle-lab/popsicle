---
task_id: T-CU-0020
slug: workspace-state-dir
title: "我把 popsicle 状态放到本机工作目录（workspace_id）"
journey_stage: onboarding
audience: ["ai-coding-agent", "maintainer"]
task_type: 配置任务
decision_ref: PDR-008
last_updated: 2026-12-01
intent_kind: configure
involved_features: ["cli", "workspace", "storage"]
prerequisites:
  - "已安装 popsicle CLI"
related_intents:
  - "cli-ux/collaboration#CollabI8ConcurrentIssueCreateDistinct"
  - "cli-ux/collaboration#CollabI9WorkspaceStateOutsideRepo"
related_next_tasks:
  - T-CU-0019
  - T-CU-0021
fact_cite:
  - "products/cli-ux/decisions/pdr/PDR-008-collaboration-multisession.md"
  - "products/cli-ux/decisions/adr/ADR-034-workspace-state-dir.md"
---

# 我把 popsicle 状态放到本机工作目录（workspace_id）

## 本 task 可解答

- popsicle 的 issue / run 状态存在哪？
- 为什么 worktree 里 `issue list` 结果一致？
- 换机器了状态怎么办？
- 复制仓库开新项目为什么 `doctor` 告警？

## 前提与限制

**你需要先**：安装 popsicle CLI。

**本 task 受以下限制**：

- 仓库的 `.popsicle/` 只有 `project.yaml`（含 `workspace_id`）与可选定制流水线；状态库、阶段文档、证据、观测数据、模块缓存都在 `$POPSICLE_HOME/workspaces/<workspace_id>/`（默认 `~/.popsicle`）
- 找不到 `project.yaml` 或缺 `workspace_id`：直接报错，`next` 提示 `popsicle init`——没有退回旧 `.popsicle/state.db` 的逻辑
- 个人版只支持一台机器；不提供升级迁移命令、不从 git 重建（D21）
- 换机器：用户自行把工作目录推到一个 git 仓库再拉下来；推之前结束所有会话并执行 `popsicle admin checkpoint`（WAL 并回 `state.db`）

## 完成路径

1. **新项目**：`popsicle init` 写 `.popsicle/project.yaml`（含新生成的 `workspace_id`，提交它）并建工作目录。
2. **任一处打开**：从 cwd 向上找 `.popsicle/project.yaml` 读 `workspace_id`；主检出、worktree、同机另一个 clone 解析到同一个工作目录，`issue list` 结果一致。
3. **复制仓库开新项目**：`doctor` 发现 `roots.json` 同 id 下不同项目名时告警；在新项目执行 `popsicle init --new-id` 只换 `workspace_id`。
4. **不要这个项目了**：`popsicle project remove <name> --purge` 删除注册项与工作目录。

## 可观察的成功标志

主检出与任一 worktree 里 `issue list` 返回相同集合；`popsicle doctor` 输出 `workspace_id` 与 `state_path`；仓库 `.popsicle/` 下无 `state.db` / `runs/` / `artifacts/`。

形式化定义：见 `collaboration.intent#CollabI9WorkspaceStateOutsideRepo`。

## Related Next Tasks

- **[T-CU-0019 - 同机多会话并行推进 Issue](../daily-ops/T-CU-0019-parallel-sessions-issue.md)** —— 状态只有一份后做多会话并行
- **[T-CU-0021 - 生成项目进度上下文](../daily-ops/T-CU-0021-progress-context.md)** —— 从工作目录状态库生成进度简报

## 反向引用

- `PDR-008-collaboration-multisession.md` § Consequences
- `ADR-034-workspace-state-dir.md`

## Charter Compliance

- [x] frontmatter 8 个必填字段齐全
- [x] 文件长度 ≤ 250 行
- [x] title 是完整人话句子
- [x] 「本 task 可解答」有 3-5 个用户原话问句
- [x] 完成路径无「如果……则……」分支
- [x] Related Next Tasks ≥ 1 个

`Decision-Ref: PDR-008`
