# ADR-044 · 机器登记库与身份

> **Status**: Accepted
> **Date**: 2026-12-31
> **Product**: cli-ux
> **Source-Issue**: PROJ-13（feature-arch-spec run 01MB432MEF9NBV7TM1HBD5RGEG）
> **Source-RFC**: [RFC-0005](../../proposals/accepted/RFC-0005-machine-registry.md)
> **Source-PDR**: PDR-016
> **Related**: ADR-034（工作目录）· ADR-042（团队存储协议）

## Context

机器跨项目存在，现有状态却按 workspace 存放。PDR-016 要求一台机器只登记一次、一处暂停全部项目可见、第一版只管本机但能扩展到多机。
辩论比较了四个存放位置：workspace 状态库会得到每个项目一份记录，并改变团队存储协议的版本；`global.json` 没有事务；
团队服务端断网时让本机不知道自己能否接单。独立的登记库没有这些问题。

## Decision

1. 登记库是 `$POPSICLE_HOME/machines.db`，独立于任何 workspace 的 `state.db`；写操作用 `BEGIN IMMEDIATE`。
2. 同一台机器由 `host_key` 认出：系统机器标识（macOS `IOPlatformUUID`、Linux `/etc/machine-id` 或 `/var/lib/dbus/machine-id`、
   Windows `MachineGuid`）加固定前缀后的 SHA-256，唯一约束。只存摘要，任何输出都不含它。对外标识 `id` 是首次登记时生成的 ULID，永不改变。
3. Linux 没有系统标识时，用 `$POPSICLE_HOME/machine-key` 里的随机值。系统应有标识却读取失败时命令报错，不登记。
4. 重复登记只更新静态信息与显式给出的名字；管理状态、关联与 `id` 不变。
5. 在线由最近在线时间算出（120 秒），不存布尔值；执行命令的机器刷新自己的记录，别的记录只读不改。时间在未来超出同样长度按失联处理。
6. 可用判定是 `storage::machines` 里唯一的纯函数，返回全部原因；没有原因才可接单。CLI、HTTP API 与以后的队列都用它。
7. 登记库用 `PRAGMA user_version` 记格式版本；遇到更新的版本拒绝打开并提示升级 popsicle。
8. 每台机器的登记库是该机器记录的权威。团队服务端不保存机器，`storage::schema_version()` 不变。

## Consequences

| Path | Change |
|---|---|
| `crates/storage/src/machines.rs`（新） | 登记库、身份、观察、可用判定 |
| `crates/cli-ux/src/machine.rs`（新） | 命令执行与展示 |
| `crates/cli-ux/src/lib.rs`、`exec.rs`、`main.rs`、`i18n.rs` | 命令解析、分发、帮助 |
| `crates/cli-ux/src/serve/routes.rs`、`crates/api-spec/openapi.yaml` | `/v1/machines` 端点 |
| `intent-coder/guides/commands.md` | 命令说明 |

- 已有项目、run 与工作目录不受影响，不需要迁移；没有登记机器时其它命令照常工作。
- 同一台机器上不同的 `$POPSICLE_HOME` 各有一份登记库。引入名额时必须指定由谁管理。
- 克隆虚拟机时若系统标识也被复制，要重新生成它。
- 多机汇总、远端上报要另写决策；数据结构已允许多条记录，在线判定不用改。

## Intent Impact

| Intent 层 | block | 影响 |
|---|---|---|
| machine.intent | `RegisterMachine`、`RenameMachine`、`OfferMachineToProject`、`PauseMachine`、`ResumeMachine`、`RetireMachine` | 新增 |

## Approval

- **Status**: Accepted（adr 阶段代批；辩论中的用户回复为【模拟输入】，用户没有逐条确认）
- **Approval date**: 2026-12-31
