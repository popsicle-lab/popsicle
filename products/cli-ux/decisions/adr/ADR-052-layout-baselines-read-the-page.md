# ADR-052 · 布局基线核对渲染后的页面

> **Status**: Accepted
> **Date**: 2027-01-01
> **Product**: cli-ux
> **Source-Issue**: 本地开发工作单 PROJ-67（隔离状态库，platform-refactor run 01MB8GCQHFBK9W872WMSR4RB94）
> **Related**: ADR-018（分栏布局）· ADR-041（网页第二版）· ADR-047（shadcn 与设计变量）· ADR-051（渲染核对）

## Context

`cli-ux-ui-modern` 的 003、004、005 在 ADR-047 与 PROJ-51 之后一直失败：它们找的 `LoadingState.tsx`、`issues-layout-peek`、`run-layout-split`、`explorer-split` 已经改名。
逐条核对，四项行为都还在：页面载入时有提示；issue 在列表旁边打开；run 的文档在阶段旁边打开；产品的规则在目录旁边打开。

| 基线 | 原来保护什么 | 现在在哪里 |
|---|---|---|
| 003 | 外壳：路由、切换工作区、命令面板、载入提示 | `app/`、`components/Loading.tsx` |
| 004 | 列表与详情并排 | `pages/issues/Issues.tsx`、`IssuePeek.tsx` |
| 005 | 阶段与文档并排；目录与内容并排 | `pages/RunDetail.tsx`、`pages/specs/PromiseMap.tsx` |

## Decision

1. 三条基线渲染真实页面，核对两栏都在、各是各的内容；路由核对地址能回到原来的页面；载入提示在四个页面上核对。
2. `RunDetail` 改用 `useLoad` 取数，和其它页面一样：文档与审批随工作区变化刷新，切换 run 时不留旧内容。行为不变，没有新的设置。
3. 渲染的公共部分放在 `ui/scripts/render.mjs`，ADR-051 的核对共用它。

## Consequences

- 真正的像素位置取决于浏览器，仍由页面查看核对；基线只核对结构。

## File Manifest

| 文件 | 改动 |
|---|---|
| `ui/scripts/{render,check-layout,check-workflow-ui}.mjs` | 渲染核对 |
| `ui/src/pages/RunDetail.tsx`、`ui/src/hooks/useApi.ts`、`ui/src/lib/api.ts` | 改用 `useLoad`，去掉没人用的两个函数 |
| `tests/golden/cli-ux-ui-modern/` | 003、004、005 与 `baseline.yaml` |

## Approval

- **Status**: Accepted（要求来自协调者 2027-01-01 的收尾任务；写法由 agent 决定）
