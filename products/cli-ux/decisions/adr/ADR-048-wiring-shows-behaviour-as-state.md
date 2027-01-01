# ADR-048 · 验收装配代码看到的错误行为，要落在子句上

> **Status**: Accepted
> **Date**: 2027-01-01
> **Product**: cli-ux
> **Source-Issue**: 本地开发工作单 PROJ-63（隔离状态库，platform-refactor run 01MB8C0CXH5XF0Q2WJF5T5ME6X）
> **Related**: PDR-022（植入错误核对验收）· PDR-033（红灯只认观察到的违反）

## Context

PDR-033 之后，测试里的 panic 只说明测试没跑成。`crates/accept` 的装配代码却有一些断言是在**操作执行之后**核对行为的，
例如“没报告就删掉了东西”“打开的是别的阶段”。实现真的错在这里时，对应子句成了 `blocked`：门禁仍然不通过，但说不出是哪条子句被违反，红灯也认不出来。
最后一轮植入错误核对 79 处，7 处因此没有归到预期的子句。

## Decision

1. **操作之前**的准备用 `set_up()`、`expect`、`assert!`：不成立就是测试没跑成。
2. **操作之后**看到的错误行为不用 panic，落到状态或结果上：
   能写进字段的写进字段（例如打开了别的阶段，`shown` 记 -1）；
   该拒绝却做下去的，按“做了”返回；
   该做到、却给出没法用的回答，用 `served(…)?` 按“没有做到”返回。
   没有拒绝条件的操作，intent-lang 把这种返回算作测试没跑成，所以这类操作先用状态表达；实在没有字段可写的才用 `served`，门禁照样不通过。
3. 手写测试对需求的判断用 `claim!`，其余断言照旧。
4. `scripts/accept-mutants.py` 每处植入的错误都要落在写明的子句上；改动装配代码之后整份重跑，不只跑相关的几处。

## Consequences

- 改动只在 `crates/accept/src/` 与 `scripts/accept-mutants.py`；需求、绑定与产品代码不变。
- “议题只留下第一个成员”这处植入的错误，使准备阶段就不成立，改为核对 `VerifyTopic/complete`；另加一处只影响加入的，核对 `JoinTopic/counted`。

## File Manifest

| 文件 | 改动 |
|---|---|
| `crates/accept/src/lib.rs` | 新增 `served` |
| `crates/accept/src/{collaboration,coordination,map,metrics,pack,queue,team,topic}.rs` | 操作之后的断言改成状态或结果 |
| `scripts/accept-mutants.py` | 改一处预期子句，新增一处 |

## Approval

- **Status**: Accepted（由最后一轮验证的实测引出；写法由 agent 决定）
