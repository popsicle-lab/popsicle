# ADR-049 · 候选 intent-lang 怎么用，红灯归因怎么升级

> **Status**: Accepted
> **Date**: 2027-01-01
> **Product**: cli-ux
> **Source-Issue**: 本地开发工作单 PROJ-64（隔离状态库，platform-refactor run 01MB8DXBKD1R9CK9XQXQ72QGNB）
> **Related**: PDR-033（红灯只认观察到的违反）· PDR-018（按版本读工件）· ADR-045（固定 intent-lang 版本）

## Context

PDR-033 依赖报告里的 `failure`。写得出它的 intent-lang 只有未发布的候选（95001a9），版本号仍是 `0.6.0`，工件版本仍是 2，与已发布的 0.6.0（9bc644b）一样。

在 PR 22 的红灯提交 `d77c782` 上用两份二进制各跑了一遍：

| `metrics.intent`，`--expect fail` | 9bc644b（已发布） | 95001a9（候选） |
|---|---|---|
| 原样，装配代码漏 `detail` | 23 条 `failed` | 2 条违反，19 条出错，2 条阻塞 |
| 只补 `detail` | 11 条 `failed`，2 条阻塞 | 8 条违反，5 条阻塞 |

## Decision

1. 不按版本号区分两者。能不能当红灯证据，只看报告里有没有 `failure` 和它写了什么；记录里的工具写明提交号。
2. 候选二进制经 `INTENT_BIN` 或单独的 `PATH` 使用，不覆盖 `~/.local/bin/intent`，不写进 `packaging/intent-lang-pin.toml`。
3. 升级次序：intent-lang 发布带 `failure` 的版本 → 改固定版本 → 同步 `intent-coder/vendor/intent-lang/` 的技能原文与版本行，去掉指引里关于占位写法的更正 → 发布 popsicle。
4. 在那之前，`vendor/` 保持 0.6.0 原文，与它不同的占位写法写在 `acceptance-verifier` 指引里，以指引为准。
5. 换了 intent-lang，`environment` 的输出跟着变，原有检查结果不再沿用，要重跑；已经通过的红灯记录不追认、不改写。

## Consequences

- 只装已发布的 0.6.0 时，日常的 `accept` 照常，`red` 阶段过不去并提示换新版重跑。CI 用的就是这一版，所以本仓库的新交付在第 3 条完成前要用候选版跑红灯。
- `crates/cli-ux/tests/quality.rs` 逐个以 PR 22 的五个 intent 为目标核对：别的 intent 违反或出错，不算这个 intent 的红灯。

## File Manifest

| 文件 | 改动 |
|---|---|
| `crates/cli-ux/tests/quality.rs` | PR 22 两种情况、两份二进制、五个目标 |
| `intent-coder/skills/acceptance-verifier/guide.md` | 占位写法以指引为准 |

## Approval

- **Status**: Accepted（要求来自协调者 2027-01-01 的补充；升级次序由 agent 拟定，发布由主人决定）
