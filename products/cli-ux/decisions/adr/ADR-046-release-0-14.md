# ADR-046 · 0.14 版本线：存储契约改变，团队服务端与客户端一起升级

> **Status**: Accepted
> **Date**: 2027-01-01
> **Product**: cli-ux
> **Source-Issue**: PROJ-45（platform-refactor run 01MB7GJKBX6E4K8TCTWAM8KKFY）
> **Supersedes**: ADR-045 Decision 1、Decision 2（团队存储协议不变、议题与依赖放在文件里）
> **Related**: ADR-042（团队存储协议）· PDR-029 · PDR-030

## Context

0.13.0 之后主干有两批改动：团队模式的本地副本与界面提速（PDR-029），议题与 issue 先后进状态库（PDR-030）。
后者给状态库加了三张表和五个操作，`storage::schema_version()` 从 `c5d82f219c614614` 变为 `dd905d04aaec1755`。
按 CollabI17，版本不同的客户端与服务端互相拒绝，所以必须同时升级。

## Decision

1. 这次发布是 0.14.0。0.14 的客户端只能连用 0.14 的 `storage` 构建的 `popsicle-team`，反过来也一样。
2. 先发布 popsicle 0.14.0，再发布依赖这个标签的 `popsicle-team` 0.2.0。服务端第一次打开已有的 workspace 时补上新表，不需要手工迁移。
3. 升级的顺序：停掉各机器上的工作，部署服务端，再升级全部客户端并重启 `popsicle serve`。
4. 个人模式直接升级；0.13 用文件存的议题与先后在第一次打开时导入。降回 0.13 能继续用，但看不到 0.14 里建的议题。
5. 技能包内容变了，版本从 0.9.0 升到 0.10.0。

## Alternatives

- **服务端同时接受新旧两种契约**：不要。旧客户端会继续把议题写进文件，同一份状态两处记录，正是这次要去掉的。
- **议题留在文件里，只发界面与提速**：不要。用户要求议题进数据库；文件也守不住跨机器的约束。

## Consequences

- `crates/cli-ux/Cargo.toml`、`Cargo.lock`、`intent-coder/module.yaml`。
- 服务端部署之后、客户端升级之前，团队模式的命令都报 `team-schema`，写明升级哪一边。

## Approval

- **Status**: Accepted（用户 2027-01-01 同意这批改动与上一批一起发版，并要求议题进数据库；版本号与升级顺序由 agent 决定）
