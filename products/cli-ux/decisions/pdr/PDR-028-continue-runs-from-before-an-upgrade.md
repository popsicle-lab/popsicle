# PDR-028 · 升级前开的 run 按它开始时的阶段继续

> **Status**: Accepted
> **Date**: 2026-12-31
> **Product**: cli-ux
> **Source-Issue**: PROJ-38（feature-spec run 01MB4Y379Q6DF2WMC2F5A0ZQEN）
> **Partially-Supersedes**: PDR-021 Decision 4 的「没有锁的旧 run 用当前选择」
> **Related**: PDR-022（交付流水线增加 red 阶段）

## Context

PDR-021 起，run 开始时锁定流水线。之前开的 run 没有锁，PDR-021 让它们用当前选择的包。PDR-022 又给几条交付流水线加了 `red` 阶段，
当前流水线的阶段数于是和旧 run 记下的不同，旧 run 打不开：查看、继续都报错，只要有一个这样的 issue 没关，`popsicle next` 就整个失败。
发 0.13.0 前用 0.12.2 开的 run 验证升级时发现。

## Decision

1. 没有锁的 run 按状态库里记下的阶段继续：阶段的名字、顺序与个数都不变，后来新增的阶段不加进去。
2. 每个阶段做什么、有哪些检查，取当前流水线里同名阶段的定义；对新增阶段的依赖忽略。检查不会因此变少。
3. 当前流水线里找不到同名阶段时报错，写明缺哪个，不猜。
4. 有锁的 run 不受影响，照锁定的流水线。

## Intent Mapping

| 行 | intent | task |
|---|---|---|
| 1 | `ContinueOldRun` | T-CU-0035 |

## Consequences

- `products/cli-ux/intents/pack.intent` 增 `OldRun` 与 `ContinueOldRun`；T-CU-0035 增一条验收。
- 交付：`crates/cli-ux/src/workspace.rs` 的 run 加载，`crates/accept/`。

## Approval

- **Status**: Accepted（用户 2026-12-31 要求发版；升级会让旧 run 打不开，做法由 agent 决定）
