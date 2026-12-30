# PDR-018 · 识别 intent-lang 的工件版本，给出规格变更对照

> **Status**: Accepted
> **Date**: 2026-12-31
> **Product**: cli-ux
> **Source-Issue**: PROJ-17（feature-spec run 01MB44Z7EFJGCJBN6FHNXZG60Z）
> **Related**: PDR-015（门禁记录）

## Context

intent-lang 主干把 `intent.acceptance_report`、`intent.diff`、`intent.impact` 升到 v2；已发布的 0.5.0 仍输出 v1。
popsicle 现在不看工件的 `kind` 与版本：`checks.accept.assert` 只读一个字段，v2 新增的「条件从没成立」不会显示，
将来版本里字段含义变了也会照旧放行。规格 PR 也没有可读的变更说明。astra-faber 一次验收产出十几份按产品的报告，
证据文件是它自己汇总的，真正的结论在同一证据目录的各份报告里。

## Decision

1. **按 `kind` 与 `schema_version` 识别**，各工件独立计版本。支持 acceptance_report 1、2，diff 与 impact 2，symbols 1。
   不认识的版本明确报出工件、版本与该升级哪一边，不猜字段。
2. **检查执行后读取证据目录里本次写出的全部验收报告**，在记录里加 `acceptance`：已通过、失败、未触发、待人工、没有证据、未知、阻塞、跳过各多少条，
   以及报告份数、协议版本与工具版本。v1 报告没有触发信息，「未触发」「未知」写成未提供，不写 0。
3. **执行判定与门禁策略分开**：`status` 仍由退出码与 `assert` 决定；`acceptance.policy` 是报告自己的门禁结论（可能是 `pass-with-pending`）。
   通过但有没验过的子句时，`detail` 写明条数。
4. **读不懂就不放行**：证据里有不支持的验收报告版本时检查判为失败。
5. **规格变更对照**：`popsicle product changes <产品> [--base <提交>] [--head <提交>] [--run <run>]`。默认起点是 run 的起点，
   没有 run 时是与远端默认分支的分叉点；默认终点是当前工作区。输出可直接放进 PR 的 Markdown：受影响的目标、每个操作前提变严 / 变松、
   保证增强 / 减弱、拒绝与可改范围的变化、例子、判断不了的原因。前提收紧单独列为「可能拒绝原来接受的调用」，不只给破坏性总数。
6. 带 `--run` 时原始工件存进该 run 的证据目录，保留工具版本。
7. 装的 intent 不支持时说明已装版本与需要的协议版本，不给部分结果。

## Intent Mapping

| 行 | intent | task |
|---|---|---|
| 1 | `AcceptCheckNeedsKnownReport`、`ReportUnprovenClauses` | T-CU-0030 |
| 2 | `DescribeSpecChanges` | T-CU-0031 |

## Consequences

- 新增 `products/cli-ux/intents/artifacts.intent`、`tasks/daily-ops/T-CU-0030-read-acceptance-result.md`、`T-CU-0031-describe-spec-changes.md`。
- 交付：`crates/cli-ux`（`intent_artifacts.rs`、`spec_changes.rs`、`gate.rs`、命令与 API）、`crates/api-spec/openapi.yaml`、`intent-coder/guides/commands.md`。
- 固定的 intent 版本不变：v2 的能力要等 intent-lang 发版后升级才能用。

## Approval

- **Status**: Accepted（要求来自用户的开发计划 P0b；命令名与 Decision 4 由 agent 决定）
