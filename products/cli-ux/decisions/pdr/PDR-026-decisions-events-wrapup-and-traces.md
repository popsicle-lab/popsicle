# PDR-026 · 待答问题与决定、事件、收尾核对、反例回放

> **Status**: Accepted
> **Date**: 2026-12-31
> **Product**: cli-ux
> **Source-Issue**: PROJ-33（feature-spec run 01MB4FGRJQ2CFZ2PKFT1KM3T7M）
> **Partially-Superseded-By**: PDR-032（Decision 10：要不要 PR 由项目的交付方式决定）
> **Related**: PDR-018（工件版本）· PDR-022（子句证据）· PDR-023（议题与下一步）· PDR-024（产品地图）· PDR-025（主干与 PR）

## Context

要人回答的问题散在对话和文档里：谁问的、有哪些选项、定了什么、为什么搁置，之后查不到；等回答的 issue 看起来和能做的一样。
外部工具想在“可以开始”“检查完成”时接着做，只能反复跑命令自己比较。交付时说“做完了”，PR 其实没合并，或目录里还有没提交的改动。
intent-lang 能推演多步操作并给出反例，也能把反例放到实现上回放，popsicle 还读不到这些结论。

## Decision

### 待答问题与决定

1. `popsicle decision ask` 记录一个问题：背景、选项、关联的 issue 或议题、谁问的。回答写明选了哪项、谁定的、理由。
2. 问题默认挡住它关联的 issue：未决定时，`next` 把它列在等待里，`issue start` 与 `stage complete` 拒绝并写明是哪个问题。`--not-blocking` 只作记录。
3. 搁置必须写原因和恢复条件；条件可以是一段话，也可以是某个 issue 关闭。搁置不等于决定，关联的 issue 仍然等着。条件里的 issue 关闭后提示可以重提。
4. 回答必须写 `--by`。同一个会话既提问又回答时照样记录，但标为“自问自答”，在列表和收尾核对里都看得到。Agent 不得代替用户回答，这条仍由项目约定约束，popsicle 只让它看得见。
5. 决定存为状态目录里的文件（`artifacts/_decisions/`），随团队同步。已决定的不能改，只能另提一个取代它。

### 事件

6. `popsicle events` 输出事件：`ready`（可以开始或继续）、`decision_needed`、`decided`、`decision_due`（搁置条件已满足）、`check_finished`、`mainline_broken`。
   事件是某个事实第一次被看到，带递增序号；`--since <序号>` 续读，`--wait <秒>` 等到有新事件或超时。
7. 同一个事实只出一次；事实消失后再次出现算新事件。第一次使用时，已有的检查结果不补发。
8. popsicle 不启动、不通知任何会话或外部服务，由外部工具自己续读。主干要加 `--mainline` 才去问 GitHub。
9. 序号与已见事实记在本机状态目录，不同步：两台机器各读各的。

### 收尾核对与独立复查

10. `popsicle wrapup <issue 或议题>` 只读核对：目录里有没有未提交或未推送的改动、PR 的真实状态、当前登录有没有合并权限、未决定的问题、阶段是否都完成、复查是否满足。逐条写“好 / 没好 / 不知道”，问不到的写不知道。
11. **独立复查**默认不要求。`workflow.independent_review: true` 时，PR 要有一份批准：批准人由托管服务认证，不是 PR 作者，也不是其中任何提交的作者，并且批准的就是当前头提交。
    会话数量、会话标签都不能当作独立的依据。

### 反例与回放

12. 检查写出 `intent.exploration` 或 `intent.replay` 工件时，popsicle 读取并另行记录，不并入子句证据。三种证据分开显示：模型在界内没有找到反例、实现走完轨迹没有坏、真实端到端验收。
13. 检查因此不通过的情形：推演找到反例（没有故意去掉规则时）、推演没做完或不支持、回放复现了反例、回放出错或不支持。版本不认识同样不通过。
14. 展示推演的范围：对象与上限、碰到了哪些上限、没有打开的故障、没有进入模型的操作；反例逐步列出；同一份模型的回放结论列在旁边，模型对不上时写明。
15. 推演与回放的命令由项目绑定成检查，popsicle 不自己决定跑什么。

## Intent Mapping

| 行 | intent | task |
|---|---|---|
| 1 | `AnswerDecision`、`ShelveDecision`、`WorkOnIssue` | T-CU-0048 |
| 2 | `ReportEvent` | T-CU-0049 |
| 3 | `CountReview`、`FinishDelivery` | T-CU-0050 |
| 4 | `AcceptTraces` | T-CU-0051 |

## Consequences

- 新增 `products/cli-ux/intents/coordination.intent` 与四个 task。
- 交付：`crates/cli-ux/src/` 的 `decisions.rs`、`events.rs`、`wrapup.rs`、`traces.rs`，命令、API 与页面，`crates/accept/`。
- 推演与回放需要比 0.5.0 新的 intent-lang。

## Approval

- **Status**: Accepted（要求来自用户的开发计划 P9；默认挡住 issue、事件取“第一次看到”、复查身份取自托管服务由 agent 决定）
