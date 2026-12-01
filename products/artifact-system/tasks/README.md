# artifact-system — Tasks 索引

> **Status**: 4 task 已实现；上下文装配、条目抽取、WorkItem 改名三项已按 PDR-002 移除
> **Last-Updated**: 2026-12-01

5 个固定旅程阶段。**缺一不可，也不允许第 6 个**（intent-coder/skills/prd-writer/references/task-organization.md）。

| 旅程阶段 | 任务数 | 已实施 | 健康度 |
|---|---|---|---|
| `onboarding/` | 1 | 1 | ✅ 已实现 + 锚点 verified（last_verified 2026-06-09）|
| `daily-ops/` | 2 | 2 | ✅ 已实现 + 锚点 verified（last_verified 2026-06-09）|
| `troubleshooting/` | 1 | 1 | ✅ 已实现 + 锚点 verified（last_verified 2026-06-09）|
| `admin/` | 0 | 0 | n/a |
| `lifecycle/` | 0 | 0 | n/a |

## Task 清单（PDR-001、PDR-002）

| Task | 旅程 | 标题 | acceptance/invariant |
|---|---|---|---|
| T-AS-0001 | onboarding | 读懂文档制品怎么生产/读回 | DocumentRoundTrips（承接）|
| T-AS-0002 | daily-ops | doc create 存盘一字还原 | DocumentRoundTrips |
| T-AS-0003 | daily-ops | doc check 章节 + checklist | GuardChecklistCompleteIffNoUnchecked |
| T-AS-0005 | troubleshooting | guard 未知类型排查 | EvaluateGuard |

## 命名约定

task 文件命名：`<旅程阶段>/<动词-名词-短语>.md`（小写连字符）。
每个 task 文件**必须**带 YAML frontmatter（id / acceptance refs / intent refs）——见 prd-writer 模板。

## 何时新增 task

- 由 prd-writer 在产出 PRD 五件套时铺；不在 bootstrap 期间手工添加
- 已存在的 task 的进度由 `popsicle context --product artifact-system` 汇总

## 健康度统计

> 由 living-doc-author 在重跑时刷新（doc-sync-weekly · PROJ-96 · 2026-07-08）。

| 旅程阶段 | Task 数 | 平均行数 | 上次更新最久的 task | 未引用的 task |
|---|---|---|---|---|
| onboarding | 1 | 58 | T-AS-0001（29 天前）| 无 |
| daily-ops | 2 | 58 | T-AS-0002–0003 | 无 |
| troubleshooting | 1 | 58 | T-AS-0005（29 天前）| 无 |
| admin | 0 | — | — | — |
| lifecycle | 0 | — | — | — |
