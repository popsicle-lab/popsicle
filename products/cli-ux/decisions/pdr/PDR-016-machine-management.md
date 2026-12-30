# PDR-016 · 通用机器管理

> **Status**: Accepted
> **Date**: 2026-12-31
> **Product**: cli-ux
> **Source-Issue**: PROJ-13（feature-arch-spec run 01MB432MEF9NBV7TM1HBD5RGEG）
> **Related**: ADR-044（登记库与身份）· PDR-013（引擎留在客户端）· ADR-034（工作目录）

## Context

用户 2026-12-31 交付的开发计划把机器管理定为第一个新增功能（P1），后续的构建角色、名额、本机队列与远端执行都建立在它之上。
popsicle 目前没有「机器」：会话表与同步记录里只有一个主机名字符串，状态按 workspace 存放，两个项目看不到它们用的是同一台机器，
也就没有地方表达「这台机器总共有多少资源」和「现在不接新任务」。

用户的约束：先做通用抽象，不为某个项目特制；第一版只调度本机，架构要能支持多机；popsicle 不管理 Agent 会话，不实现具体构建。

## Decision

1. **机器统一登记，项目通过关联使用**。一台机器一条记录；项目用 `workspace_id` 识别，同一仓库的多个检出与 worktree 是同一个项目。
2. **身份与名字分开**。标识由 popsicle 生成并保持不变；显示名可改、可重复。主机名、IP、目录、仓库都不作身份。
   重复登记、改名、重启、关联更多项目都不产生第二条记录。
3. **四类信息分开**：静态信息（系统、架构、CPU、内存与磁盘总量）、动态观察（最近在线、可用内存与磁盘、观测时间）、
   管理状态（可接单 / 暂停 / 停用，带原因与时间）、项目使用范围。读不到的资源显示未知，不猜。
4. **能否接单是算出来的，并给出全部原因**：停用、暂停、失联、当前项目没有关联，各是一种原因，可同时出现。
   失联的机器不能接单，过期的观测标为过期。
5. **关联是授权**：没有关联的项目能看到机器，但不能使用。登记不自动关联当前项目。
6. **暂停只影响新任务**：不终止在跑的任务。暂停与停用的区别是预期：暂停会恢复，停用表示不再使用；两者都用 `resume` 回到可接单。
   重复登记不改变管理状态。
7. **权威记录**：每台机器保存并决定自己的记录，个人版与团队模式相同。团队服务端本期不保存机器信息，也不参与接单判定，
   因此不存在第二个调度方，客户端与服务端的存储协议不变。多机汇总与远端派单另写决策（计划 P8）。
8. **命令**：`popsicle machine register | list | show | rename | link | unlink | pause | resume | retire`；HTTP API 有对应端点，结果与 CLI 相同。

### 本期边界

- 没有执行器、资源池、名额、任务队列与网页界面。
- 本期没有任务队列，所以暂停不拦 `stage complete` 在当前命令里直接执行的门禁；队列（计划 P3）接单时使用同一个判定。
- 忙不是管理状态，名额占用在 P2 / P3 引入。

## Intent Mapping

| 行 | 核心声明 | intent | task |
|---|---|---|---|
| 1 | 登记后同一台机器恰有一条记录，管理状态不变 | `RegisterMachine` | T-CU-0028 |
| 2 | 改名只改显示名 | `RenameMachine` | T-CU-0028 |
| 3 | 只有已关联、可接单、在线的机器能给项目用 | `OfferMachineToProject` | T-CU-0028 / T-CU-0029 |
| 4 | 暂停不影响在跑的任务，恢复后可接单 | `PauseMachine` / `ResumeMachine` / `RetireMachine` | T-CU-0029 |

## Consequences

- 新增 `products/cli-ux/tasks/admin/T-CU-0028-register-machine.md`、`T-CU-0029-pause-machine.md`；`tasks/README.md`、`PRODUCT.md` 更新。
- 新增 `products/cli-ux/intents/machine.intent`。
- 技术方案见 ADR-044；交付另开 feature-delivery。

## Approval

- **Status**: Accepted（用户 2026-12-31 在开发计划中定下目标、边界与验收场景；命令名与 Decision 4–7 的细节由 agent 按计划拟定，prd 阶段代批）
