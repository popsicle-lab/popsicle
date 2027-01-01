---
task_id: T-CU-0025
slug: team-mode-shared-workspace
title: "我在两台机器上同时推进同一个 workspace"
journey_stage: daily-ops
audience: ["maintainer", "ai-coding-agent"]
task_type: 操作指南
decision_ref: PDR-013
last_updated: 2027-01-01
last_verified: 2027-01-01
intent_kind: produce
involved_features: ["team", "remote-store", "sync"]
prerequisites:
  - "开发机上运行 popsicle-team 服务端（只监听 127.0.0.1）"
  - "另一台机器能经 SSH 端口转发访问服务端"
  - "持有服务端发给你的令牌"
limits:
  - "门禁在执行命令的机器上跑，结果直接作为证据（不核对 CI）"
  - "服务端连不上时命令报错，不能离线工作"
  - "worktree 路径只在创建它的机器上可用"
related_intents:
  - "cli-ux/collaboration#CollabI14RemoteWriteIsAtomic"
  - "cli-ux/collaboration#CollabI15CrossMachineNumbersDistinct"
  - "cli-ux/collaboration#CollabI16TeamUnreachableFailsClosed"
  - "cli-ux/collaboration#CollabI17SchemaVersionMustMatch"
  - "cli-ux/collaboration#CollabI18SyncNeverOverwritesUnsyncedEdits"
  - "cli-ux/team#ServeHeldAnswer"
  - "cli-ux/team#MergeSharedRecord"
related_next_tasks:
  - T-CU-0019
  - T-CU-0020
fact_cite:
  - "products/cli-ux/decisions/pdr/PDR-013-team-mode-remote-state.md"
  - "products/cli-ux/decisions/adr/ADR-042-team-mode-remote-store.md"
  - "products/cli-ux/decisions/pdr/PDR-029-team-copy-merge-and-cache.md"
  - "products/cli-ux/decisions/pdr/PDR-030-topics-in-the-state-db.md"
---

# 我在两台机器上同时推进同一个 workspace

## 本 task 可解答

- "Mac 和开发机能不能共用一份 issue / run 状态？"
- "两台机器同时建 issue 会不会撞号？"
- "在 Mac 上写的阶段文档，开发机上能看到吗？"
- "服务端连不上会怎样？"
- "两台机器改了同一份文档怎么办？"
- "议题存在哪里，另一台机器看得到吗？"

## 前提与限制

团队模式按 workspace 开启：某台机器上的某个 checkout 执行 `popsicle team connect` 后，这个 workspace 的状态库与阶段文档、证据都以
服务端为准；其它 workspace 仍是个人版。引擎（门禁、guard、边界检查）在你执行命令的那台机器上跑。

议题与 issue 先后在服务端的状态库里，每次修改是一个事务，不会冲突（PDR-030）。待答问题是同步的文件：两台机器改不同的部分时
自动合并，只有把同一处改成不同的值才算冲突。
谁在写哪个目录只记在本机，因为目录本来就属于一台机器。

## 完成路径

1. 建立隧道（Mac 上）：`ssh -C -N -L 4200:127.0.0.1:4200 dev@<开发机>`（`-C` 压缩，快照小约 10 倍）。
2. 在 checkout 根目录执行 `popsicle team connect http://127.0.0.1:4200 --token <令牌>`。
3. `popsicle team status` 确认：服务端版本、表结构版本一致、延迟、同步状态。
4. 照常工作：`issue create`、`issue start`、`doc create`、`doc check`、`pipeline stage complete`。每条命令前后自动同步阶段文档与证据。
5. 另一台机器上同样 connect 后，`issue list`、`pipeline status`、`doc show` 看到同一份状态。
6. 出现 `sync-conflict:<path>` 时，对比 `<path>.theirs`，用 `popsicle team resolve <path> --keep mine|theirs` 解决。

## 可观察的成功标志

- 两台机器并发建 issue，号互不相同、没有丢失。
- A 机 `doc check` 过的文档，B 机 `doc show` 内容一致，可以在 B 机完成下一阶段。
- 两台机器同时给一个议题各加一个成员，两个都在，不报冲突。
- 服务端没有变化时，再次查询不重新传内容；有变化时立刻看到。
- 隧道断开时命令报 `team-unreachable` 并给出重建隧道的命令，本机状态库没有新写入。

形式化定义：[`collaboration.intent`](../../intents/collaboration.intent) `CollabI14`–`CollabI18`。

## Related Next Tasks

- **[T-CU-0019 - 同机多会话并行推进 Issue](T-CU-0019-parallel-sessions-issue.md)**
- **[T-CU-0020 - 状态移到本机工作目录](../onboarding/T-CU-0020-workspace-state-dir.md)**

## Charter Compliance

- [x] frontmatter 必填字段齐全
- [x] 文件长度 ≤ 150 行
- [x] title 是完整第一人称句子
