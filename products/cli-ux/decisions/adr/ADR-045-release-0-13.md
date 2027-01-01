# ADR-045 · 0.13 版本线：团队存储协议不变，固定 intent-lang 0.6.0

> **Status**: Accepted
> **Partially-Superseded-By**: ADR-046（Decision 1、2）
> **Date**: 2026-12-31
> **Product**: cli-ux
> **Source-Issue**: PROJ-37（platform-refactor run 01MB4XG9BBST3XTR4Q85QBT0M8）
> **Related**: ADR-042（团队存储协议）· PDR-011（安装器与固定版本）· PDR-021（技能包版本）

## Context

0.12.2 之后主干多了机器与队列、技能包管理、质量门禁、议题、产品地图、外部证据、决定与事件、度量，去掉了 `admin sync-intent-coder` 与两个 HTTP 端点。
这些改动不是补丁，但正在使用的团队服务端是按 0.12 的存储协议构建的，协议一变客户端就连不上。
intent-lang 0.6.0 带来产品名称与摘要、生命周期、推演与回放，popsicle 的页面已按它的输出写好，0.5.0 上只能显示“工具不输出”。

## Decision

1. 这次发布是 0.13.0。`storage::schema_version()` 与 0.12.0 相同，0.12 的团队服务端不用升级；测试固定这个值。
2. 新增的状态（议题、依赖、决定、技能包选择）放在会同步的文件里，不进状态库；机器、队列与事件只在本机。
3. `packaging/intent-lang-pin.toml` 固定 v0.6.0，安装器与 CI 都用它。最低可用版本仍是 0.3.0；缺的输出由页面写明原因。
4. `intent-coder/vendor/intent-lang` 的技能同步到 0.6.0。
5. 技能包内容变了，版本从 0.8.0 升到 0.9.0。以后只要包的内容在发布之间有变化，版本就要变：技能包对照按版本归组，同一版本号两份内容会混在一起。

## Alternatives

- **叫 0.12.3**：不要。去掉了命令、流水线多了 `red` 阶段，升级的人会以为只是修补。
- **同时改团队存储协议，把议题与决定放进状态库**：不要。要与 `popsicle-team` 一起发布，这次没有必须这样做的需求。

## Consequences

- `crates/cli-ux/Cargo.toml`、`Cargo.lock`、`packaging/intent-lang-pin.toml`、`intent-coder/module.yaml`、`intent-coder/vendor/intent-lang/`、
  `crates/storage/tests/schema_contract.rs`、`intent-coder/guides/commands.md`、T-CU-0051。
- 升级后 intent-lang 换了版本，声明了 `environment` 的检查会重跑一次，不沿用旧结果。
- 0.12 开的 run 升级后按原来的阶段继续（PDR-028）。反过来不行：0.12 打不开 0.13 开的、带 `red` 阶段的 run，共用一个 workspace 的机器要一起升级。
- 用 0.4、0.5 写的绑定不用改。验收可能新报 `unexercised`：条件从没成立过的子句不再算通过。

## Approval

- **Status**: Accepted（用户 2026-12-31 要求发布；版本号与不改协议由 agent 决定，非危险阶段代批）
