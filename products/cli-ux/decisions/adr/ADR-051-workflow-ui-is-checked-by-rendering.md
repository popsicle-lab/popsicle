# ADR-051 · 产品健康结论补回“任务”标签，界面基线核对渲染结果

> **Status**: Accepted
> **Date**: 2027-01-01
> **Product**: cli-ux
> **Source-Issue**: 本地开发工作单 PROJ-66（隔离状态库，platform-refactor run 01MB8F3GFGCSXZQ3WZB8ZYXRS8）
> **Related**: ADR-022（P2 产品健康、P5 图）· ADR-023（issue 关联任务）· PDR-031（规格阅读）· PDR-036（只有验收显示绿色）

## Context

规格页改版（a393f5c）删掉了 `ProductHealthPanel`，它的数字搬到了产品页的“任务”标签，但丢了两处：总体结论，以及缺 `ARCHITECTURE.md` 的提示。没有决策批准去掉它们。
`golden-005` 只核对组件文件在不在：改名就失败，而功能丢了一半时，也只能靠文件名碰巧报出来。

## Decision

1. “任务”标签显示文档健康度：总体结论（良好、有欠账、有严重问题）、原有数字、引擎的提示。结论取自 `scan_product_health`，网页不另算，门槛不变。
2. 缺 `ARCHITECTURE.md` 单独提示一次，和以前一样不影响总体结论。缺 `PRODUCT.md` 由引擎的提示说，网页不重复。
3. 健康度不用绿色，并写明它只看文档齐不齐，不代表规则验收过。
4. `golden-005` 用接口的回答渲染真实页面，再核对看得到什么：三种结论、有无架构文档、任务正文里的图、issue 的任务与按任务搜索。不新增依赖，用已有的 Vite 与 react-dom。

## Consequences

- 组件改名、搬家不会让基线失败；少显示一项会失败。
- `useTheme`、`useDark` 给出服务端取值，页面因此可以在 Node 里渲染。设置页在加载完成之前没有内容，仍按源码与构建产物核对。

## File Manifest

| 文件 | 改动 |
|---|---|
| `ui/src/components/ProductHealth.tsx`、`ui/src/pages/specs/Product.tsx` | 健康度 |
| `ui/scripts/check-workflow-ui.mjs`、`ui/src/lib/theme.ts` | 渲染核对 |
| `tests/golden/cli-ux-roadmap-workflow/golden-005-ui-workflow.sh`、`baseline.yaml` | 断言迁到页面 |
| `crates/cli-ux/tests/product_health.rs` | 引擎的三种结论与架构文档 |

## Approval

- **Status**: Accepted（协调者 2027-01-01 选定恢复方案；用渲染核对由 agent 决定）
