# PDR-019 · 构建角色、执行器、资源池与名额

> **Status**: Accepted
> **Date**: 2026-12-31
> **Product**: cli-ux
> **Source-Issue**: PROJ-19（feature-spec）
> **Related**: PDR-016、ADR-044（机器登记库）· PDR-020（本机队列使用这里的分配）

## Context

机器已有唯一身份，但说不出它能做什么、同时能承担多少。检查只有一条命令，没有写它要什么平台、什么工具、多重。
没有一份共用的预算，两个项目会同时在一台机器上各跑一个重任务。GitHub 的 runner 也可能在同一台机器上，由 GitHub 派单。

## Decision

1. **机器声明能力**：角色（`roles`，如 `build`、`dev`，一台机器可以有多个）、工具（`tools`，任意标签）、名额总数（`slots`）。
   系统与架构取自登记信息。名额必须显式配置，没有配置时为 1，不按 CPU 核数猜。
2. **检查声明需求**：`checks.<名字>.resources`，含 `slots`（成本，默认 1）、`exclusive`（互斥资源名，同一台机器上同名的只能有一个在用）、
   `os`、`arch`、`role`、`tools`、`pool`。检查声明能力，不写机器名。
3. **执行器是通道，不是机器**：每台机器有零到多个执行器，写明由谁派单。`local` 由 popsicle 派单，登记机器时自动创建；
   `github-actions` 由 GitHub 派单，只作登记，popsicle 不向它派任务，也不把它算作可用通道。
4. **资源池是选机器的分组**：一台机器可以在多个池里。池不带名额，占用总是记在机器上。
5. **一份预算**：占用记录写明机器、执行器、池、项目、成本与互斥资源。判断与写入在登记库的同一个 `BEGIN IMMEDIATE` 事务里，
   不论从哪个执行器、池、项目申请，同一台机器的占用合计不超过名额总数。
6. **不满足时给出全部原因**，并区分两类。不兼容：系统、架构、角色、工具不符，不在池里，没有可派单的执行器，成本超过总数，没有关联，停用。
   暂时不行：名额已满，互斥资源被占用，暂停，失联。前者等下去不会好。
7. 多台机器都合适时，先选剩余名额多的，相同时选先登记的。
8. 调低 `slots` 不影响已有占用，占用降到新总数以下之前不再分配。
9. 登记库格式升到 2，打开旧库时在事务里升级；旧程序遇到新格式拒绝打开（ADR-044 Decision 7）。
10. `popsicle machine fit <检查>` 列出每台机器能否承接当前项目的这个检查与原因，不占用名额。

## Intent Mapping

| 行 | intent | task |
|---|---|---|
| 1 | `ReserveMachine`、`ReleaseReservation` | T-CU-0032 |

## Consequences

- `machine.intent` 增加两条规则；新增 `tasks/admin/T-CU-0032-declare-build-resources.md`。
- 交付：`crates/storage/src/machines.rs` 与新的 `resources.rs`、`crates/cli-ux`（`machine.rs`、`project_config.rs`、API）、`crates/api-spec/openapi.yaml`、`intent-coder/guides/commands.md`。
- 本期没有任务队列，`stage complete` 直接执行的检查不占名额。

## Approval

- **Status**: Accepted（要求来自用户的开发计划 P2；单一整数预算、Decision 7–8 由 agent 决定）
