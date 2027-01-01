# ADR-047 · 网页界面的组件与设计变量

> **Status**: Accepted
> **Date**: 2027-01-01
> **Product**: cli-ux
> **Source-Issue**: PROJ-47（platform-refactor run 01MB7KX7T9HN2P599MVFHG3T5P）
> **Related**: ADR-038（网页 UI）· ADR-041（网页 UI 第二版）· PDR-031（机器、规格、项目三类页面）

## Context

界面的样式全靠手写：一份 2015 行的 `index.css`，213 个类里约 53 个没人用，字号 13 种，弱化文字的对比度在 3.6 到 4.05 之间。
样式没有放进 `@layer`，会压过 Tailwind 的工具类；只有深色；`npm run lint` 缺配置，跑不起来。下拉、弹窗、命令面板的键盘与焦点都要自己补。

| 方案 | 结论 |
|---|---|
| shadcn/ui + Base UI | 采用：已在用 Tailwind 4 与 React 19；源码进仓库，可以逐页替换 |
| Mantine | 不用：另带一套样式体系，与 Tailwind 重叠 |
| Ant Design | 不用：视觉风格重，定制与迁移成本高 |
| 继续手写 | 不用：焦点、键盘、浮层都要自己维护 |

## Decision

1. 组件用 shadcn/ui 的 Base UI 版，源码放在 `ui/src/components/ui/`，由本仓库维护；不保留没人用的组件，`shadcn` 命令行不作为依赖。
2. 表格用 TanStack Table，只经 `DataTable` 使用。不引入图表库，条形用 CSS。
3. 颜色只用设计变量，每个变量有浅色与深色两个值；默认跟随系统，可以固定。
4. 手写样式只留布局类，全部在 `@layer components` 里。
5. 字号五种；正文颜色在每种底色上的对比度至少 4.5:1，由 `npm run lint` 计算核对。
6. 写法与检查清单在 `ui/DESIGN.md`；`.devin/skills/` 里的 `shadcn` 与 `web-design-guidelines` 固定版本，先审过内容再放进来。

## Consequences

| Path | Change |
|---|---|
| `ui/src/components/ui/`（新） | 组件源码 |
| `ui/src/components/{DataTable,Segmented}.tsx`、`ui/src/app/ThemeMenu.tsx`、`ui/src/lib/theme.ts`（新） | 表格、分段切换、主题 |
| `ui/src/index.css` | 设计变量与少量布局类 |
| `ui/eslint.config.js`、`ui/scripts/check-contrast.mjs`（新） | `npm run lint` |
| `ui/DESIGN.md`（新） | 界面规范 |
| `.devin/skills/{shadcn,web-design-guidelines}/`（新） | 给 agent 的写法与检查 |

- 上游组件修了问题不会自动得到，要自己比对后合入。
- 首个脚本包从约 91 KB 变为约 182 KB（gzip，含 PDR-031 的页面）；服务在本机，影响小。
- `npm run lint` 还没有接进 CI，提交前要自己跑。

## Intent Impact

没有。组件与颜色不改变行为，不写规则；页面行为见 PDR-031。

## Approval

- **Status**: Accepted（组件库与浅色主题由用户 2027-01-01 选定；其余条款由 agent 拟定，adr-close 阶段代批）
- **Approval date**: 2027-01-01
