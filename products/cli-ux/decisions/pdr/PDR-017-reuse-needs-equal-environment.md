# PDR-017 · 复用门禁结果前核对执行环境

> **Status**: Accepted
> **Date**: 2026-12-31
> **Product**: cli-ux
> **Source-Issue**: PROJ-15（feature-spec run 01MB441JMDZ6GHXESXNRZGP7EG）
> **Partially-Supersedes**: PDR-015 Decision 2（增加环境条件、明确失败的范围）、Decision 8（跨机器来源不再无条件可用）
> **Related**: ADR-044（怎样认出同一台机器）

## Context

用户 2026-12-31 的开发计划要求：切换工具链后重验；跨机复用前要有可比较的执行环境和项目的等价策略，不能验证等价时不复用。
复核 PDR-015 的实现（尚未发版）发现两处不满足：

1. 团队模式会把别的机器的门禁记录同步到本机。只要提交与配置相同就会沿用，不管那台机器是什么平台、装了什么版本的工具。
   同一台机器上换了工具链而没有新提交，也会沿用旧结果。
2. 声明了 `scope` 的检查，若某次执行时 `scope` 命令失败而检查本身也失败，这条失败记录没有单位，不会挡住任何单位；
   之后 `scope` 恢复时会越过它沿用更早的通过结果，违反「以最近一次真正执行的结果为准」。用测试复现过。

## Decision

1. **等价策略由项目按检查声明**：`checks.<name>.environment: <命令>`，打印结果除提交之外还依赖的东西（工具版本、平台等）。
   popsicle 不解释内容，把输出原文记进记录；来源记录的输出与当前完全相同才算等价，不论在哪台机器上执行。
2. **没有声明时只沿用同一台机器执行的结果**。用 ADR-044 的系统标识再做一次摘要来认，记录里不含系统标识，也不要求机器已登记。
   认不出机器时不沿用。
3. **`environment` 命令失败或没有输出时照常执行**，结果不能当来源，并在记录里写明。
4. **范围不明的失败挡住全部单位**：声明了 `scope` 而记录里没有单位的失败，算作所有单位的最近一次执行。
5. 环境不同的失败不挡沿用：它说明的是另一个环境里的结果。
6. PDR-015 的其余条件不变。没有环境信息的旧记录不能当来源，每个检查先执行一次。

本仓库的 `unit` 与 `spec` 声明 `environment`，打印平台、Rust 与 intent 版本。

## Intent Mapping

| 行 | intent | task |
|---|---|---|
| 1 | `ReuseCheckResultOnSameCommit`（增加 `same_environment`） | T-CU-0027 |

## Consequences

- 修改 `products/cli-ux/tasks/daily-ops/T-CU-0027-reuse-check-results.md`、`products/cli-ux/PRODUCT.md`、`products/cli-ux/intents/acceptance.intent`。
- 交付另开 feature-delivery：`crates/cli-ux`（`check_reuse.rs`、`gate.rs`、`project_config.rs`、`workspace.rs`）、`crates/storage/src/machines.rs`（取机器标识）、
  `intent-coder/guides/commands.md`、`.popsicle/project.yaml`。
- 已开启 `reuse` 又没有声明 `environment` 的项目：同一台机器换工具链仍会沿用，跨机器不再沿用。
- 团队存储协议不变，记录只增加带默认值的字段。

## Approval

- **Status**: Accepted（要求来自用户的开发计划 P0；默认只认同一台机器、环境按原文比较由 agent 决定，prd 阶段代批）
