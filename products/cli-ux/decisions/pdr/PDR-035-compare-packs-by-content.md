# PDR-035 · 技能包按实际内容对照

> **Status**: Accepted
> **Date**: 2027-01-01
> **Product**: cli-ux
> **Source-Issue**: 本地开发工作单 PROJ-58（隔离状态库，feature-spec run 01MB87SW9S8M349JX648Q1ZKQ8）
> **Partially-Supersedes**: PDR-027 Decision 11、Decision 13 里“版本”的含义
> **Partially-Superseded-By**: ADR-050（`versions[].pack` 保持字符串或 null，身份放在 `content`）
> **Related**: PDR-021（run 锁定包的版本与摘要）· PDR-027（研发度量）

## Context

`metrics packs` 按 `名字@版本` 分组。技能包的内容可以改而版本号不变：本机就有两份 `intent-coder@0.10.0`，摘要不同。
它们被算成一组，既看不出改动的影响，还会拿混在一起的一组去和别的版本比。用仓库里现有内容的 run（没有摘要）与锁定之前的 run 又被合成一个“版本未知”。

## Decision

1. 分组的依据是 run 锁定的**内容摘要**。同名同版本、摘要不同是两组，显示时都带摘要的前 12 位。
2. 没有摘要的分两种，各自单列：**仓库里的内容**（`live`，随提交变化，不是一个固定版本）与**历史未知**（run 开始时还没有锁）。两种都列出数目，都不参与对照，也不和固定内容混在一组。
3. 对照只在两份固定内容之间：同一条流水线、同一类 issue、两边各不少于 5 个完成的 run。不够时写“样本不够”与两边各有几个，不给差值。
4. 依旧不下“更好”的结论。

## Intent Mapping

| 行 | intent | task |
|---|---|---|
| 1、2 | `GroupRunsByPack` | T-CU-0053 |
| 2、3 | `ComparePacks` | T-CU-0053 |

## Consequences

- `products/cli-ux/intents/metrics.intent` 修改，T-CU-0053 更新。
- `metrics packs` 的 `versions[].pack` 改为对象（名字、版本、摘要、来源），读取它的工具要跟着改。
- 交付：`crates/cli-ux/src/metrics.rs`、`metrics_cli.rs`、`ui/src/pages/Metrics.tsx`、`crates/accept/`。

## Approval

- **Status**: Accepted（要求来自用户 2027-01-01 派发的复核改进第 5 项；分组与显示方式由 agent 决定）
