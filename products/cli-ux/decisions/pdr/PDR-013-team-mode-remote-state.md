# PDR-013 · 团队模式：两台机器共享一个 workspace

> **Status**: Accepted
> **Extended-By**: PDR-025（外部证据：默认不信任，项目逐项声明）
> **Date**: 2026-12-03
> **Product**: cli-ux
> **Source-Issue**: PROJ-124（feature-arch-spec run 01M8Y3Z8N49M642X6GDH89Z6YT）
> **Related**: PDR-008（个人版 / 团队版划分）· ADR-042 · RFC-0004
> **Partially-Supersedes**: PDR-008 Decision 4 中「团队服务端」的形态描述（由本 PDR 与 ADR-042 重新定义）

## Context

维护者要在 Mac 和开发机（ECS）上同时推进同一个 workspace（astra-faber、popsicle 自身）。个人版只支持一台机器：状态库、
阶段文档和门禁证据都在本机 `~/.popsicle/workspaces/<workspace_id>/`。两台机器各开一份会各自编号、各自记 run，无法合并。

## Decision（用户裁决 2026-12-03）

1. **引擎留在客户端**：门禁、guard、边界检查、晋升判定都在执行命令的那台机器的 checkout 里跑（代码就在那里）；
   服务端只托管共享状态——状态库与状态文件（阶段文档、门禁证据），并负责令牌认证。
2. **本机门禁可信**：团队模式下客户端本机执行的门禁结果直接作为证据上传。CI 证据（原 ADR-039 Decision 2、`CollabI11`）不做，
   等 astra-faber 有 CI 后另开 spec。
3. **服务端用 SQLite**：每个 workspace 一个状态库，表结构与个人版完全相同（同一份 schema 代码）。
4. **已有状态导入服务端**：开发机上 popsicle 与 astra-faber 的状态库、阶段文档、证据一次性导入，编号与历史连续。
5. **部署**：服务端在开发机上以 systemd 用户服务运行，只监听 127.0.0.1；Mac 经 SSH 端口转发接入；每日备份。
6. **按 workspace 开启**：一台机器上的某个 workspace 执行 `popsicle team connect <url>` 后进入团队模式；连接信息与令牌只存本机，
   不进 git。其它 workspace 仍是个人版。
7. **连不上就报错**：服务端不可达、令牌无效、表结构版本不一致时命令直接失败并给出 next，不做离线排队，不写本机状态库。
8. **服务端在私有仓库 `popsicle-team`**：清空旧的 agent-server 骨架，从头开发，并用 popsicle 管理它自己的开发。

## Consequences

### Task File Updates (required by this PDR)

- [x] 新增 `products/cli-ux/tasks/daily-ops/T-CU-0025-team-mode-shared-workspace.md`

### PRODUCT.md Top-Level Updates

- [x] § Tasks Catalog：daily-ops +1
- [x] § Committed Roadmap：新增 PDR-013 行

### Intent Updates

- [x] `collaboration.intent`：新增 goal「两台机器共享一个 workspace」与 `CollabI14`–`CollabI18`；删除 `CollabI11CiEvidenceMatchesHeadSha`
  及其类型（本机门禁可信，CI 证据不在路线内）

### Risk Side-Effects

| Risk | 触发条件 | 缓解 |
|------|---------|------|
| 每条写操作多次往返，经 SSH 隧道变慢 | Mac 到开发机延迟 30–80 ms | 远程事务按操作批量发送；读操作合并为快照读；验收记录实测耗时 |
| 文档在 A 机改完、B 机还没看到 | A 机还没跑下一条 popsicle 命令 | 每条命令前后自动同步；`doc check` 是必经步骤，届时一定上传 |
| 服务端挂掉两台机器都停 | 开发机重启、进程崩溃 | systemd 自动重启；每日备份；`popsicle team status` 诊断 |

## Validation Plan

- `intent check --strict products/cli-ux/intents` 通过。
- 交付验收：两个客户端（不同 `POPSICLE_HOME` 模拟两台机器）连同一服务端，并发建号不撞；一台建 run 写文档，另一台能读到并推进下一阶段；
  双方改同一文档报冲突；断开服务端后命令失败且本机无写入。

## Approval

- **Status**: Accepted（用户 2026-12-03 选定方案；prd 阶段代批）
