# PDR-033 · 红灯只认观察到的行为违反

> **Status**: Accepted
> **Date**: 2027-01-01
> **Product**: cli-ux
> **Source-Issue**: 本地开发工作单 PROJ-56（隔离状态库，feature-spec run 01MB86NWWTV2J20C398H4A9MQW）
> **Partially-Supersedes**: PDR-022 Decision 3、Decision 4 里“被违反”的判断依据
> **Related**: PDR-018（按版本读工件）· PDR-022（红灯与转绿）· PR 22 的评审说明 · intent-lang 95001a9（未发布）

## Context

PR 22 的红灯阶段，装配代码漏了一个字段：测试还没碰到被测行为就崩了，intent-lang 0.6.0 却把失败算到测试涉及的全部子句头上，报告里是 23 条 `failed`。
popsicle 只看 `status`，于是当成 23 条红灯。补上字段之后，真正观察到违反的是 8 条，另外 5 条没能执行到。

两条路径都有这个问题：intent-lang 的报告，和 popsicle 自己的 `scripts/accept.sh`（手写测试一失败就写成 `failed`）。
intent-lang 候选 95001a9 在 `intent.acceptance_report` 版本 2 里加了 `failure`：失败的性质、发生在哪一步。版本号没变，用这个键区分。

## Decision

1. 子句的失败分三种，逐条记下：
   **违反**：操作执行了，读回来的结果不对，报告写明 `failure.origin: violation` 且 `gap: violated`；
   **没跑成**：准备、绑定、调用、读状态、收尾出错，或测试没执行（`gap` 为 `errored`、`not-run`、`unattributed`）；
   **没过，来源不明**：旧报告只写 `failed`，没有 `failure` 这个键，或其中的取值不认识。
2. **红灯**要目标子句里至少一条是“违反”。没跑成、来源不明、条件没触发、被更早的失败挡住、别的规则失败、命令非零退出、没有报告、空报告都不算，原因逐类写明条数。
3. 红灯通过时，记录里另列没能放到测试里的目标子句；它们不是红灯证据。
4. **转绿**不变：当初违反的每一条后来都真正通过。“通过但不知道条件有没有触发”不算转绿。
5. 三种失败都让验收不通过，都退回给拥有该子句的 issue。显示时分开写：违反、没跑成、没过（来源不明）。
6. **旧格式**：版本 1 与没有 `failure` 键的版本 2 照常读，其中的 `failed` 是来源不明，不能当红灯，提示用写得出来源的 intent-lang 重跑。
   已经存下的红灯记录不改写、不追认；已经过了红灯阶段的 run 按当时记下的子句转绿。不认识的工件版本照旧拒绝。
7. popsicle 自己的手写测试用专门的断言声明“需求被违反”，只有它失败才写 `origin: violation`；别的 panic 不写来源。没有失败时不写这个键，所以 CI 里的 0.6.0 照常可用。

## Intent Mapping

| 行 | intent | task |
|---|---|---|
| 2 | `ProveRed` | T-CU-0038 |
| 1、6 | `ReadClauseFailure` | T-CU-0038 |
| 4 | `ConfirmGreen`（不变） | T-CU-0038 |

3、5、7 由测试核对。

## 迁移

- 只装了 intent-lang 0.6.0 的项目升级 popsicle 之后，`red` 阶段过不去，提示需要新版。**发布这一版 popsicle 之前，intent-lang 要先发布带 `failure` 的版本**，并改 `packaging/intent-lang-pin.toml`；本批不改固定版本。
- 占位实现要写成什么也不做、正常返回；抛异常或 `todo!()` 的占位不再是红灯。

## Consequences

- `products/cli-ux/intents/quality.intent`；T-CU-0038。
- 交付：`crates/cli-ux/src/{intent_artifacts,quality,product_map}.rs`、`scripts/accept.sh`、`crates/accept/`、`ui/`、`intent-coder/guides/commands.md`。

## Approval

- **Status**: Accepted（要求来自用户 2027-01-01 派发的复核改进第 3 项；协议由 intent-lang 会话提供；没跑成与来源不明分开显示由 agent 决定）
