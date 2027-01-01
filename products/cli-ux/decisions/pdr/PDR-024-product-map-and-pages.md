# PDR-024 · 产品地图与机器、议题、技能包、规格变更页面

> **Status**: Accepted
> **Date**: 2026-12-31
> **Product**: cli-ux
> **Source-Issue**: PROJ-29（feature-spec run 01MB4CE4B7R30QC6WJ2PK4N5JN）
> **Supersedes**: 产品页现有的文本扫描与 intent 关系图（没有对应的决策记录）
> **Partially-Superseded-By**: PDR-031（Decision 8 的默认卡片、Decision 10 的页面形态）；PDR-032（Decision 3、4 的显示与汇总）
> **Related**: PDR-018（规格变更）· PDR-019 / PDR-020（机器与队列）· PDR-021（技能包）· PDR-022（子句证据）· PDR-023（议题）· ADR-041（网页界面）

## Context

产品页靠逐行找 `intent ` 与 `// task:` 列规则，再拼一张兜底图：看不出产品做什么、承诺了什么、哪些验过。
机器、队列、议题、技能包与规格变更都有命令和 API，但没有页面。intent-lang 已能输出产品摘要、能力、承诺、生命周期。

## Decision

### 产品地图

1. 数据只来自 `intent symbols`、task 文档与验收记录。popsicle 不再扫描 `.intent` 文本，删除兜底图与 intent 的 mermaid 输出。
2. 层次是 产品 → 能力 → 承诺（goal）→ 规则（intent、safety）→ 子句与例子。名字、摘要、顺序和说明原样取自输出；没有分组就平铺；没有被任何承诺引用的规则单列为“未归类”。
3. 每条子句给出最近一次验收的结论，写明 run、提交、是否就是当前提交。工作区有改动或提交不同时，标为“不是当前提交”，不当作当前结论。
4. **没有证据是单独一种状态**，不算通过也不算失败。规则、承诺、能力的汇总：有子句被违反为“违反”；全部子句通过为“成立”；其余为“未证明”，并给出各状态的条数。
5. 证据取每个需求文件离当前提交最近的那次验收结果（同一提交取最后一次），成功或失败都算，含议题合验。失败的子句可以反查到规则、承诺与能力。
6. **缺什么说什么**：没有 intent、版本太旧、工件版本不认识时，整页给出原因；工具能用但不输出产品摘要或生命周期时，只在那一块说明需要更新的 intent-lang，其余照常显示。
7. 有生命周期时显示状态、初态与终态、转移及其操作、条件；点转移看到依据的子句与证据。
8. `popsicle product map [<产品>]` 给出同一份数据的文字版；`GET /v1/products/{id}/map` 与 `GET /v1/views/products` 是读接口。网页默认卡片，可切表格。

### 其他页面

9. **议题**：`next` 的回答、成员进度、依赖、所在机器与目录、分支、PR、合验结果；可以发起合验。
10. **机器与队列**：每台机器的名额与占用者、能不能接单与原因；任务在等什么、每次尝试在哪跑、结果与日志位置；可以暂停、恢复、取消、重试。
11. **技能包**：已安装版本、当前选择、谁在用；可以切换，页面写明只影响新的 run。
12. **规格变更**：选产品与起点，分四组：可能拒绝旧调用方、承诺减弱或删除、承诺增强或新增、不确定；带例子、受影响的承诺，以及对应规则在当前提交上的证据。
13. 页面只调用已有的命令与 API，不另有一套判断。不做终端与聊天管理。

## Intent Mapping

| 行 | intent | task |
|---|---|---|
| 1 | `ShowClause`、`SummarizeRules`、`PlaceRules` | T-CU-0043 |
| 2 | `GroupSpecChanges` | T-CU-0044 |

## Consequences

- 新增 `products/cli-ux/intents/map.intent` 与两个 task。
- 交付：`crates/cli-ux/src/product_map.rs`、`workspace_readers.rs`（去掉文本扫描）、`spec_changes.rs`、命令与 API、`ui/src/pages/`、`crates/accept/`。
- `GET /v1/graph/intents` 删除，由产品地图代替。

## Approval

- **Status**: Accepted（要求来自用户的开发计划 P7；页面划分与汇总规则由 agent 决定）
