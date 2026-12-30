# PDR-025 · 主干健康、外部证据与委托执行、合并顺序

> **Status**: Accepted
> **Date**: 2026-12-31
> **Product**: cli-ux
> **Source-Issue**: PROJ-31（feature-spec run 01MB4E5PA3NX8FWXMD51JN5TDM）
> **Extends**: PDR-013 Decision 2（CI 证据当时留待另开规格）
> **Related**: PDR-015 / PDR-017（证据复用与环境）· PDR-019（GitHub Actions 是执行通道）· PDR-022（按子句判定）· PDR-023（议题与依赖）

## Context

PR 合并之后主干是否还是绿的，要到 GitHub 上翻；变红时也说不清是哪次合并造成的。
有些检查只有构建机跑得动，结果却不能给阶段用：PDR-013 只认本机执行的门禁。
直接按“同一个提交、CI 是绿的”放行不可靠：`pull_request` 事件检出的是临时合并提交，工作流文件可能被同一个 PR 改过，环境与检查配置也可能不同。

## Decision

### 主干（只读）

1. `popsicle mainline` 向托管服务查询默认分支上最近的提交与各项检查，以及打开的 PR 的头、基线、检查与能否合并。查不到就说明原因，不用旧数据冒充。
2. 每项检查分别给出最后一次通过与其后首次失败的提交，以及两者之间的合并。取消、跳过、还在跑、没有结果不算失败，也不算通过。
3. **归因**只在证据充足时给出：最后通过与首次失败之间恰好一次合并。区间里不止一次合并时列出全部，写明说不清是哪一次。

### 外部证据的信任

4. **默认不信任任何外部来源。** 项目在 `checks.<名字>.external` 写明某一个工作流文件，就是声明：对这项检查，这个工作流的结论与本机等价。
5. 外部结果由 `popsicle check run <名字> --out <目录>` 产生：在工作流的检出里执行项目配置的那条检查，写出结果清单（实际检出的提交、是否干净、检查配置指纹、产品、起点、环境、每份文件的摘要）与报告。
6. 采用一份外部结果，以下缺一不可：
   - 来源是本仓库（不是 fork）的这个工作流，事件是 `workflow_dispatch` 或 `push`，运行已完成且成功；
   - 工作流文件在被验的提交上与默认分支上相同；
   - 清单里实际检出的提交就是要验的提交，检出干净；
   - 检查配置指纹与产品和现在相同；
   - 清单列出的文件齐全且摘要相符。
7. 不满足的结果只展示并写明差哪一条，不放行。采用的记录写明仓库、工作流、运行编号与次数、网址，以及排队、执行、取回各用了多久。
8. 采用之后仍按子句判定（红灯、转绿、覆盖），与本机结果同一套规则。

### 委托执行

9. `popsicle check delegate <名字> --run <run>` 触发工作流。只有写了 `dispatch: true` 的检查可以；要验的提交必须已推送；同一提交、同一检查已有未结束的委托时不重复触发。
   `stage complete` 从不自己触发，只收取结果。
10. `required: true` 时没有外部结果就停下等待；否则没有外部结果时照常在本机执行。
11. runner 由 GitHub 管理，popsicle 不占用、不调度它，也不计入本机名额。结果用时间对比：`pipeline status` 的记录里有本机与外部各自的用时。
12. 直接远端调度（自己的远端执行器、跨机器分配）这次不做：委托够不够用要先用真实项目观察。需要时另开规格，并先切出不与 GitHub 共用的预算。

### 合并顺序

13. `popsicle mainline` 对打开的 PR 给出建议顺序：依赖先合并；能合并、检查在当前头上通过、不落后基线的在前。落后、有冲突、检查没过或过期、依赖没合并的，逐条写明原因。
14. 只建议。不合并、不更新分支、不解决冲突、不绕过分支保护。基线更新后头提交变了，旧证据按提交自然失效。

## Intent Mapping

| 行 | intent | task |
|---|---|---|
| 1 | `BlameMerge` | T-CU-0045 |
| 2 | `AcceptExternalResult`、`DelegateCheck` | T-CU-0046 |
| 3 | `SuggestMerge` | T-CU-0047 |

## Consequences

- 新增 `products/cli-ux/intents/external.intent` 与三个 task。
- 交付：`crates/cli-ux/src/` 的 `github.rs`、`mainline.rs`、`external.rs`，命令与 API，网页“主干”，`crates/accept/`，本仓库的 `.github/workflows/delegate.yml` 作为用例。
- 只支持 GitHub，经 `gh` 访问，用它已有的登录；popsicle 不保存凭据。

## Approval

- **Status**: Accepted（要求来自用户的开发计划 P8；清单由 popsicle 自己产生、要求工作流文件与默认分支相同、直接远端调度推迟由 agent 决定）
