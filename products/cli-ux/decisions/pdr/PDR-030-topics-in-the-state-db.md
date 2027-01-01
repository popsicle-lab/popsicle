# PDR-030 · 议题进状态库、随时追加 issue、一个议题一个 worktree

> **Status**: Accepted
> **Date**: 2027-01-01
> **Product**: cli-ux
> **Source-Issue**: PROJ-43（feature-spec run 01MB7E08S5VKRR7A7RP5QZ813B）
> **Partially-Supersedes**: PDR-023 Decision 4（存为文件）、Decision 7 后半（成员另开 worktree）；PDR-029 Decision 7 的议题与先后部分、Consequences 里「Issues 列表不再带 task」
> **Related**: ADR-042（团队模式、存储契约版本 CollabI17）

## Context

PDR-023 把议题和 issue 的先后存成状态目录里的文件，为的是不改团队存储协议。用下来有四个问题：

- **没有人用**：popsicle 和 astra-faber 两个工作区里都没有议题，也没有登记过先后。何时该建只写在 `issue-author` 指南第 204 行之后，
  agent 每次必读的 `AGENTS.md` 没提，指南的流程图里也没有这一步。
- **issue 不知道自己属于哪个议题**：关系只记在议题文件里，`issue show` 和网页的 issue 详情都看不到。
- **文件不能保证约束**：「一个 issue 只属于一个没关闭的议题」跨多个文件，两台机器同时加入各自通过检查，合并后就会违反。
- **成员可以另开 worktree**：同一个议题会散在几个目录里，还要自己并回。

## Decision

### 存储

1. 议题、成员、issue 的先后存进状态库（团队模式下是服务端的状态库）。状态库是唯一的依据，不再读写 `artifacts/_topics`、`_deps`。
2. 每次修改在一个写事务里完成，检查和写入之间不会有别人插进来。「一个 issue 只属于一个没关闭的议题」与「先后不成环」因此在两台机器之间也成立。
3. 已有的文件在第一次打开时导入一次，导入与“已导入”的标记在同一个事务里；文件留在原处，不再使用。
4. 状态库多了表与操作，存储契约版本随之改变：团队服务端与所有客户端要一起升级，版本不同时按 CollabI17 拒绝。
   服务端打开已有的 workspace 时补上新表。
5. 待答问题仍是文件，按 PDR-029 合并。

### 追加

6. 没关闭的议题随时可以追加 issue：还没开始、已经在做、成员都已待合验，或上次合验已经通过，都可以。追加之后要等它到齐，并在新的提交上重新合验。
7. 拒绝的情形：议题已关闭；issue 已关闭；issue 属于另一个没关闭的议题；issue 已经在自己的目录里开始。拒绝时写明怎么办。
8. 入口：`popsicle topic add`、`popsicle issue create --topic <议题>`、网页的议题页与新建 issue 对话框。

### 一个议题一个 worktree

9. 议题有且只有一个 worktree 和一条分支，第一个成员开始时创建，之后所有成员都在里面做。
10. 成员的 `issue start --worktree` 拒绝：要单独做，先把它移出议题。
11. 目录被删掉、分支还在时，下一个成员开始时在原分支上重建，不丢已提交的内容。

### 让 agent 用起来

12. `AGENTS.md` 模板写明：一次要做几个 issue 时，先决定合成议题、登记先后，还是各自独立。
13. `issue-author` 的流程图在创建 issue 之后加入这一步，写明判断标准与命令。
14. `issue create` 增加 `--topic <议题>` 与 `--after <KEY,...>`；任何一项不成立，issue 就不创建。
15. 创建时与没关闭的 issue 写入范围重叠，回答里列出它们并给出两种做法的命令。只建议，不自动建议题：合在一起意味着一个不过、全都不能完成。
16. `issue list`、`issue show` 与网页的 issue 显示所属议题和先后。

### 顺带

17. 契约反正要变，增加一次取回全部 issue 关联 task 的读操作，Issues 页恢复按 task 编号搜索。

## Intent Mapping

| 行 | intent | task |
|---|---|---|
| 2、6、7 | `JoinTopic` | T-CU-0040 |
| 9、10 | `StartInTopic` | T-CU-0040 |
| 2 | `AddDependency`（不变） | T-CU-0041 |
| 5 | `MergeSharedRecord`（范围收窄为待答问题） | T-CU-0048 |

3、4、11–17 由测试与页面核对。

## 不做

- 把议题迁到另一台机器：目录和未推送的提交在原来那台上，先在那里做完，或把 issue 移出来。
- 让已经在自己目录里开始的 issue 加入：它的改动在另一条分支上，合并由人来做。

## Consequences

- `products/cli-ux/intents/topic.intent`、`team.intent` 修改；T-CU-0040、T-CU-0041、T-CU-0002 更新。
- 交付：`crates/storage/`（表、操作、服务端补表）、`crates/cli-ux/src/{topics,topic_cli,next,workspace}.rs`、`intent-coder/`、`ui/`、`crates/accept/`。
- `popsicle-team` 要改用新版的 `storage` 并重新部署；部署那一刻起旧客户端不能再连。

## Approval

- **Status**: Accepted（用户 2027-01-01 要求：能往没关闭的议题追加 issue、每个议题一个 worktree、议题存进数据库，并同意上一轮的五项建议；以状态库为唯一依据、不再写文件由 agent 决定）
