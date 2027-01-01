# PDR-022 · 红灯位置、同一规则转绿与覆盖变化

> **Status**: Accepted
> **Date**: 2026-12-31
> **Product**: cli-ux
> **Source-Issue**: PROJ-25（feature-spec run 01MB48WWJFR44A3EA366TJ7YFZ）
> **Partially-Supersedes**: ADR-043 Decision 1（红灯在规约流水线的 intent-check）
> **Partially-Superseded-By**: PDR-033（Decision 3、4：只有观察到的违反才算红灯）
> **Related**: PDR-018（按子句读验收报告）· PDR-015（红灯不沿用）· PDR-021（流水线随 run 锁定）

## Context

`accept-red` 在规约流水线末尾，而规约 run 禁止改验收绑定：新写的 intent 没有绑定，生成不出测试，红灯无从谈起。
astra-faber 因此一直跳过它。判定也太粗：`--expect fail` 要求一个测试都没通过，改一条旧规则时别的规则本来就该通过；
命令因环境出错退出时，又分不清是不是红灯。验收变绿之后，没有人核对绿的是不是当初红的那条。

覆盖同样只有总数：删掉一份绑定，待人工和失败都会变少，看起来反而更好。popsicle 自己的 `accept` 一直是 skip。

## Decision

### 红灯与转绿

1. **位置**：`feature-delivery`、`fix-regression`、`migration-slice-delivery` 的第一个阶段改为 `red`：先写好或更新绑定，以及让它能编译的空实现，
   再由引擎执行 `accept-red`。四条规约流水线去掉 `accept-red`。`platform-refactor` 行为不变，不加。
2. `red` 阶段不要求单独的文档。流水线阶段可写 `guide: <技能>`，工作单给出该技能的指引但不要求它的文档。
3. **引擎按子句判定**，不看总数。报告声明预期失败（`gate.expect: fail`）时，目标是本 issue 关联 task 的 `related_intents`；没有关联时是报告里的全部 intent。
   通过的条件：每个目标 intent 都在报告里；并且至少一条目标子句被违反，或者目标子句全部由绑定写明留给人工。
4. **不算红灯**：没有写出报告（编译失败、缺工具、环境错误）、没有执行到目标 intent、只有未触发或被阻塞的子句。原因逐条写明。命令的退出码与 `assert` 不参与这个判定。
5. 目标之外的规则通过或失败都不影响红灯。目标里已经成立的子句列出来，由人判断是不是没约束到新行为。
6. **转绿**：同一 run 的验收检查通过时，红灯记录里被违反的每条子句都必须已通过，否则检查失败并列出还没转绿的子句。

### 覆盖变化

7. 引擎给每次验收记下逐条子句的结论（`<检查>.clauses.json`，摘要进检查记录）。
8. **基线**：逐个需求文件，取当前提交的祖先上、同一产品、同一检查最近一次通过的验收记录。没有就说没有基线，不当作零。
9. **分母**是两边都有的需求文件里、现在还存在的子句。分别给出：不再成立的（从通过变成别的，写明变成什么）、新增但没证明的（未触发、待人工、没有证据）、新证明的、随需求一起删除的。
   需求还在、报告里却没有了的子句算不再成立。
10. 这次没有验到的需求文件单独列出，写明上次在哪个提交验过。上次用过的绑定文件被删除、而需求文件还在时，算不再成立。
11. **策略**：`checks.<名字>.coverage` 为 `report`（默认，只显示）或 `no-loss`（有不再成立的子句时检查失败）。

### popsicle 自己的验收

12. 给关键规则写真实绑定：证据失效、机器名额、包版本锁、任务结果与提交、红灯与转绿。工作目录单写与合验随议题功能补。
    绑定调用真实实现，装配代码只换算状态，不自己得出结论。`checks.accept` 与 `accept-red` 改为执行它们。
13. 用故意写错的实现验证验收能发现问题：脚本逐个植入错误，验收必须失败在对应的子句上。

## Intent Mapping

| 行 | intent | task |
|---|---|---|
| 1 | `ProveRed`、`ConfirmGreen` | T-CU-0038 |
| 2 | `ReportCoverageChange`、`AcceptCoverage` | T-CU-0039 |

## Consequences

- 新增 `products/cli-ux/intents/quality.intent` 与两个 task。
- 交付：`crates/skill-runtime`（阶段的 `guide`）、`crates/cli-ux`（`quality.rs`、`gate.rs`、`workspace.rs`）、`intent-coder/pipelines/`、`crates/accept/`、`scripts/`、`.popsicle/project.yaml`。
- 已经开始的 run 锁定了原来的流水线，不受影响。跳过 `accept-red` 的项目多一个只执行一条命令的阶段。

## Approval

- **Status**: Accepted（要求来自用户的开发计划 P5；`red` 单独成阶段、`no-loss` 默认不开由 agent 决定）
