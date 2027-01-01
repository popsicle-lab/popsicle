# PDR-023 · 议题、依赖、工作目录单写与合验

> **Status**: Accepted
> **Date**: 2026-12-31
> **Product**: cli-ux
> **Source-Issue**: PROJ-27（feature-spec run 01MB4AA8KJDTNBK42VABP029C9）
> **Partially-Superseded-By**: PDR-030（Decision 4 改存状态库；Decision 7 一个议题只有一个 worktree）；PDR-032（Decision 6 的三种答案加上交付的下一步）
> **Related**: PDR-008（会话与认领）· ADR-034 / ADR-035（工作目录与 worktree）· ADR-044（机器登记库）· PDR-021（技能包选择）· PDR-022（按子句判定）

## Context

一次交付常由几个 issue 组成：astra-faber 的 PR 240 有七个 issue 共用一个 PR，每个都单独跑一遍完整验收。
issue 之间的先后只写在描述里，引擎不知道，也就答不出“现在该做哪个”。同一个目录里两个 issue 同时写，改动会混在一起。

## Decision

### 议题与依赖

1. **议题**（topic）聚合若干 issue，记录标题、成员、分支、起点提交、所在机器与目录、PR 地址。一个 issue 最多属于一个议题。单个 issue 不必建议题，行为不变。
2. **依赖是硬约束**：`popsicle issue depend <KEY> --on <KEY>`。会成环的依赖拒绝。被依赖的 issue 已关闭，或与它同议题且已进入待合验，才算满足；不满足时 `issue start` 拒绝并写明等谁。
3. 优先级只影响推荐的先后，不能越过依赖。
4. 议题与依赖存为状态目录里的文件（`artifacts/_topics/`、`artifacts/_deps/`），团队模式随状态同步；两边同时改同一份时报同步冲突。团队存储协议不变。
5. 技能包的选择顺序改为：issue → 议题 → 项目默认 → 内嵌包。

### 下一步

6. `popsicle next` 立即返回三种答案之一：做这个（issue、阶段与命令）；暂时不能做（等谁、为什么）；没有剩余工作。先继续已经开始的，再按优先级与编号推荐可开始的。
   不统计会话，也不限制会话数量。

### 工作目录

7. 议题成员默认共用一个 worktree 与分支 `topic/<议题>`，第一个成员开始时创建。成员加 `--worktree` 时从议题分支另开子目录，改动由使用者并回。
8. **引擎建的 worktree 一次只有一个 issue 写**。写入权记在本机登记库，写明目录、分支、起点、issue 与 run，取得与转移在一个事务里。
   开始、`pipeline next`、`doc create`、`stage complete` 时目录空闲就取得；被别的 issue 占用时拒绝并写明是谁。读不受限。
9. run 结束或进入待合验时释放。`popsicle worktree take --run <run>` 明确接手：原来的 run 从此不能在这个目录里交付，除非再接手回来。
10. 自己建的检出里同时有别的 issue 在写时只警告，不阻止，现有用法不变。写入权与构建名额互不相关。

### 合验

11. **待合验**：议题成员走到带合验检查的阶段时，文档、落盘与边界照常核对，检查本身不执行，run 停在这个阶段等待，写入权释放。
    合验检查默认是 `accept`，可用 `checks.<名字>.joint` 改。`unit` 等其他检查照常逐个执行。
12. **先单验**：成员标了 `--alone`，或改动命中 `workflow.verify_alone` 里的路径（协议、数据库结构、安全判定等由项目列出）时，照常单独执行，合验时再验一次。
13. `popsicle topic verify <议题>`：全部成员都已待合验或关闭、工作区干净时，在当前提交上对每个涉及的产品各执行一次合验检查，起点取议题的起点。
    同一提交、同一配置已经合验通过时直接用它的结果。
14. **判定**：引擎按每个成员的目标子句核对，包括当初的红灯转绿。全部通过时，所有成员引用这份证据并完成该阶段；有一个不过，谁都不完成。
15. **退回**：不通过的子句按关联 task 归到 issue，该 issue 回到进行中并列出子句；归不到任何成员的退回议题。修复后有新提交，必须重新合验，旧提交的结果不能放行。
16. 合验之后的阶段，议题内一份同技能的文档可以供全部成员使用，文档同步只写一次。
17. `popsicle topic show` 显示成员进度、目录、分支、PR 与合验结果。PR 状态向托管服务查询，查不到就显示未知，不从 issue 状态推断。
    `popsicle topic close` 要求全部成员已关闭；`workflow.close_after_merge: true` 时还要求 PR 已合并。

## Intent Mapping

| 行 | intent | task |
|---|---|---|
| 1 | `AddDependency`、`StartIssue`、`OfferNext` | T-CU-0041 |
| 2 | `TakeDirectory`、`DeliverFromDirectory` | T-CU-0040 |
| 3 | `VerifyTopic`、`CompleteMember` | T-CU-0042 |

## Consequences

- 新增 `products/cli-ux/intents/topic.intent` 与三个 task。
- 交付：`crates/storage/src/worktrees.rs`（登记库格式 4）、`crates/cli-ux/src/topics.rs`、`next.rs`、`workspace.rs`、命令与 API、`crates/accept/` 的绑定、`intent-coder/guides/commands.md`。
- 登记库升级后，旧版 popsicle 打不开它（ADR-044 Decision 7）。

## Approval

- **Status**: Accepted（要求来自用户的开发计划 P6；状态文件而不是新表、自建检出只警告、全过才完成由 agent 决定）
