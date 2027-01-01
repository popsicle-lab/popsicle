# ADR-055 · 固定 intent-lang 0.7.0，随包技能同步

> **Status**: Accepted
> **Date**: 2027-01-01
> **Product**: cli-ux
> **Source-Issue**: 本地开发工作单 PROJ-70（隔离状态库，platform-refactor run 01MB8PQR9MM2RWN86Z05RXNRHA）
> **Related**: ADR-049（升级次序，本篇执行第 3 条）· ADR-053（0.15 版本线）· PDR-033（红灯只认观察到的违反）

## Context

intent-lang v0.7.0（52fb1ea）于 2027-01-01 发布，报告写 `failure`。它与联调用的候选 95001a9 相比只改了版本号、文档与技能的一处说明，执行代码相同。报告仍是 `schema_version` 2。

## Decision

1. `packaging/intent-lang-pin.toml` 固定 v0.7.0，安装器与 CI 都用它。popsicle 0.15 的 `red` 阶段要 0.7.0 或更新；最低可用版本仍是 0.3.0，其余功能照常。
2. 判断红灯仍然只看报告里的 `failure`，不看工具版本；提示里写明要装 0.7.0，省得人去猜。
3. `intent-coder/vendor/intent-lang/` 同步到 0.7.0。占位写法已在原文里改对，`acceptance-verifier` 指引去掉“以本指引为准”的更正。
4. `tests/fixtures/intent/origin/` 里由 95001a9 写出的报告保留原样：那是真实输出，格式与 0.7.0 相同。

## Consequences

- 换了 intent-lang，声明了 `environment` 的检查会重跑一次（ADR-049 第 5 条）。
- CI 不再需要候选版就能跑红灯。

## File Manifest

| 文件 | 改动 |
|---|---|
| `packaging/intent-lang-pin.toml` | v0.7.0 |
| `intent-coder/vendor/intent-lang/`、`intent-coder/skills/acceptance-verifier/guide.md`、`intent-coder/guides/commands.md` | 同步与去掉更正 |
| `crates/cli-ux/src/quality.rs` | 提示写明版本 |

## Approval

- **Status**: Accepted（主人 2027-01-01 告知 intent-lang 已发布；次序按 ADR-049）
