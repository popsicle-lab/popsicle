# ADR-054 · 回归脚本取代 golden 链

> **Status**: Accepted
> **Date**: 2027-01-01
> **Product**: cli-ux
> **Source-Issue**: 本地开发工作单 PROJ-69（隔离状态库，platform-refactor run 01MB8JZ4TY63QBK33Y2YXT0RZ0）
> **Supersedes**: ADR-031 C2 第 2、3 条（保留 frozen baseline、`make golden` 的定义）；ADR-051、ADR-052 中脚本的位置
> **Related**: ADR-014（开发入口）· PDR-022（自有验收）

## Context

`tests/golden/` 是 2026-06 重写 popsicle 时对照新旧实现用的。旧实现当月就移出了仓库（ADR-031），脚本留了下来，又陆续加进新的检查。清点 14 组 71 个脚本：

| 情况 | 数量 |
|---|---|
| 只转调 `cargo test`，`make check` 已经会跑 | 32 |
| 其中要跑的测试早已删除：一条没跑，也算通过 | 2（TSV 读写、TSV 迁移）|
| 有自己的检查 | 39 |

14 组里有 6 组不在 `make golden` 的链上。抽查其中 3 个，都失败：两个还在用已移除的 `--spec`，一个在 worktree 里装不了 git hook。

## Decision

1. 删除 `tests/golden/`，连同对账用的 `baseline.yaml` 与说明，以及空的 `docs/baseline/`。历史在 git 里。
2. `make check` 之外仍有用的检查并成 `tests/regression/` 的 6 个脚本，`make regression` 全跑，也可以只跑其中几个：

   | 脚本 | 核对什么 | 来自 |
   |---|---|---|
   | `cli` | 帮助、错误的写法、所用的二进制与状态库；冒烟测试不碰真实状态 | command-alignment、self-host 008、sqlite 005、ui 001、usability 004 |
   | `project` | 新项目、配置、多项目切换、开工时给 agent 的上下文 | global 001、project-config、project-ui 002、weekly-health 002、new-project-bootstrap |
   | `install` | 离线安装与 sha256、git hook、工作流文件 | global 002、devops |
   | `web` | 渲染真实页面、接口两端、生产构建 | roadmap-workflow 005、ui-modern、project-config 005、project-ui 004 |
   | `pack` | 自带技能包里被点名的内容 | issue-tasks 004、roadmap-workflow 004、weekly-health 001 |
   | `requirements` | 自有验收与植入错误 | usability 010、012 |

3. 一个脚本失败后接着跑其余的，最后列出全部结果。按名字跑的测试要核对真的跑了。
4. 脚本用自己的状态目录与临时目录。`cli` 例外：它核对的就是本仓库自己的状态，只读。
5. Rust 的 `tests/golden.rs` 改名 `contract.rs`，测试名去掉编号；内容不变。`doctor` 在本仓库里不再输出 `phase_2_issue`（PROJ-11 早已完成）。

## Consequences

- 没有了的：对 TSV 的两条空转检查；对 `make fmt`、`make clippy` 的重复调用。
- 改了的：旧的 bootstrap 脚本用没填的文档完成阶段，现在核对这样做会被拒绝。
- 不动的：技能包的 `migration-*` 流水线、`golden-capture`、`equivalence-baseline` 等是给用户迁移自己项目用的能力；历史决策里的旧路径照旧。

## Approval

- **Status**: Accepted（清理并放进 0.15.0 由主人 2027-01-01 决定；保留哪些检查、怎样合并由 agent 决定）
