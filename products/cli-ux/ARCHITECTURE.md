# Architecture: cli-ux

> **Layer**: L4（实现视角）
> **Audience**: 工程师、AI agent
> **Status**: cutover-done + … + pipeline taxonomy + self-host-only（ADR-031 Accepted 2026-06-24）
> **Last-Decision-Ref**: ADR-031（PROJ-61 self-host 唯一后端 C2）

## 责任边界

cli-ux owns the `popsicle` binary command shell: argv parsing, command dispatch, output formatting, and actionable errors.

It does not own pipeline state-machine logic, document parsing, guard evaluation, context assembly, extraction, or persistence schema. Those remain in `skill-runtime`, `artifact-system`, and `storage`.

## 模块图

```
cli-ux (bin: popsicle)
  ├─ calls skill-runtime for skill/pipeline/issue/session behavior
  ├─ calls artifact-system for doc/guard/context/extractor behavior
  └─ calls storage for persistence-facing rows/files
```

## File Manifest（受 RFC 控制的目录与 crate）

| 路径 | 责任 | 状态 |
|---|---|---|
| `crates/cli-ux/src/lib.rs` | command parser, dispatcher contract, semantic shell helpers | cutover-done（ADR-008）|
| `crates/cli-ux/src/main.rs` | thin `popsicle` binary entrypoint | cutover-done（ADR-008）|
| `crates/cli-ux/src/workspace.rs` | `.popsicle/` runtime store + `WorkspaceDomain` + doctor + tool run | runtime |
| `crates/storage/src/workspace.rs` | `WorkspaceStore` trait | accepted（Phase 2 PROJ-11）|
| `.popsicle/project.yaml` | 仓库里唯一的 popsicle 文件：配置 + `workspace_id` | runtime |
| `crates/storage/src/workspace_dir.rs` | `workspace_id` → `$POPSICLE_HOME/workspaces/<id>/` 解析（不调用 git） | cutover-done（ADR-034）|
| `<state dir>/state.db` | issue / run / 阶段进度 / 文档索引（SQLite, WAL） | runtime |
| `<state dir>/{runs,artifacts,cache,telemetry,roots.json}` | 门禁证据、阶段文档、模块缓存、观测数据、检出登记 | runtime |
| `products/cli-ux/decisions/adr/ADR-010-self-hosting-phase1-cutover.md` | self-host Phase 1 cutover | Accepted |
| `products/cli-ux/intents/contracts.intent` | `CliShellDelegatesToDomainCrates` | accepted（ADR-007）|
| `products/cli-ux/decisions/adr/ADR-007-cli-ux-io-shell-boundary.md` | IO shell boundary | Accepted |
| `products/cli-ux/decisions/adr/ADR-008-cli-ux-cutover.md` | cli-ux cutover | Accepted |
| `crates/cli-ux/src/project_config.rs` | `WorkflowProfile` + approval hints | cutover-done（ADR-022）|
| `crates/cli-ux/src/workspace_readers.rs` | `scan_product_health` | cutover-done（ADR-022）|
| `ui/src/components/ProductHealth.tsx` · `ui/scripts/{render,check-workflow-ui,check-layout}.mjs` | 产品“任务”标签里的文档健康度；用接口回答渲染真实页面来核对内容与分栏 | implemented（ADR-022、ADR-051、ADR-052）|
| `crates/storage/src/sqlite.rs` | 行级读写：`StateRead` 读、`write()` 内 `BEGIN IMMEDIATE` 写、`next_counter` 原子计数；`issue_tasks` 表 | cutover-done（ADR-022/023/033）|
| `crates/cli-ux/tests/concurrency.rs` | 多进程并发 `issue create` / `doc create` / `issue start`（CollabI1、CollabI8） | cutover-done（ADR-033）|
| `intent-coder/skills/issue-author/` | 独立 Issue 创建 + task 语义关联 | cutover-done（ADR-023）|
| `ui/src/components/MarkdownWithMermaid.tsx` | task 正文 mermaid | cutover-done（ADR-022）|
| `intent-coder/guides/retro-doc-checklist.md` | retro 文档闭环指南 | cutover-done（ADR-022）|
| `products/cli-ux/decisions/adr/ADR-022-roadmap-workflow-enhancements.md` | Roadmap P1–P6 cutover | Accepted |
| `products/cli-ux/decisions/adr/ADR-023-issue-task-linking.md` | issue_tasks + issue-author | Accepted |
| `crates/cli-ux/src/workflow_catalog.rs` | Pipeline/Skill catalog 读模型 | cutover-done（ADR-027）|
| `products/cli-ux/decisions/adr/ADR-027-workflow-help-center-ui.md` | 工作流帮助 UI cutover | Accepted |
| `crates/cli-ux/src/intent_coder_resolve.rs` | 给定技能包时流水线取自包、项目覆盖还是项目自有 | implemented（ADR-028、PDR-021）|
| `crates/cli-ux/src/intent_coder_bundle.rs` | 编译期嵌入的 intent-coder | implemented（ADR-017、PDR-021）|
| `products/cli-ux/decisions/adr/ADR-028-intent-coder-unified-resolution.md` | 数据源统一 cutover | Accepted |
| `crates/cli-ux/src/pipeline_taxonomy.rs` | Pipeline canonical 名 + alias 解析 | cutover-done（ADR-029）|
| `crates/cli-ux/src/pipeline_gate.rs` | migration-slice-delivery / fix-regression 门禁 | cutover-done（ADR-029）|
| `crates/cli-ux/src/workspace.rs` `require_landed_artifacts` · `crates/cli-ux/src/gate.rs` `any_file_matches` | `stage complete` 核对技能 `artifacts[].lands_at` 声明的落盘产物（本 run 写的匹配文件；无 git 基线时只核对存在）；`pipeline next` 列出 `lands_at` | implemented（PDR-014）|
| `crates/skill-runtime/src/loader.rs` `SkillArtifact.lands_at` | 技能产物的落盘路径模式（`{product}`、`*`、`**`） | implemented（PDR-014）|
| `crates/cli-ux/src/intent_artifacts.rs` | 按 `kind` 与 `schema_version` 读取 intent-lang 工件；汇总一次检查写出的验收报告 | implemented（PDR-018）|
| `crates/cli-ux/src/spec_changes.rs` | `popsicle product changes`：两个提交之间的规格变更，Markdown 与 `intent.impact` 工件 | implemented（PDR-018）|
| `crates/storage/src/resources.rs` | 机器能力与名额、执行器、资源池；`reserve` 在一个事务里判断并占用，`denials` 给出全部原因 | implemented（PDR-019）|
| `crates/storage/src/queue.rs` | 后台检查的任务与尝试（登记库格式 3）；`plan` 决定谁先跑、谁等、为什么 | implemented（PDR-020）|
| `crates/cli-ux/src/queue.rs` · `process.rs` | 提交、调度进程、执行进程、专用检出、对账、清单与日志；`popsicle queue …` 与 `/v1/queue` | implemented（PDR-020、PDR-031）|
| `crates/cli-ux/src/packs.rs` | 技能包仓库 `$POPSICLE_HOME/packs/`：安装、选择、run 锁、内容核对、团队同步、按节读取 | implemented（PDR-021）|
| `crates/cli-ux/src/work_order.rs` | `pipeline next` 的文字形式；列表的逐行输出 | implemented（PDR-021）|
| `crates/cli-ux/src/quality.rs` | 按子句判红、判绿、与祖先提交上的结果对比覆盖；红灯只认报告写明的行为违反 | implemented（PDR-022、PDR-033）|
| `crates/accept/` | popsicle 自己的验收：绑定与装配代码；`scripts/accept.sh` 执行，`scripts/accept-mutants.py` 植入错误；操作之后看到的错误行为落在子句上 | implemented（PDR-022、ADR-048）|
| `crates/cli-ux/src/topics.rs` | 议题与依赖（状态库，检查与写入在一个事务里）、唯一的 worktree、合验、按子句退回；旧文件导入一次 | implemented（PDR-023、PDR-030）|
| `crates/cli-ux/src/next.rs` | `popsicle next`：做这个、等谁、没有剩余工作；成员都完成的议题接着给交付的下一步，不问托管服务 | implemented（PDR-023、PDR-032）|
| `crates/cli-ux/src/delivery.rs` | 交付走到哪一步、原因与下一步（`next`、`wrapup`、议题共用）；托管服务上次的回答存本机 `deliveries.json` | implemented（PDR-032）|
| `crates/cli-ux/src/topic_cli.rs` | `topic`、`issue depend`、`next`、`worktree` 命令与 `/v1/topics` 等端点的共同实现 | implemented（PDR-023）|
| `crates/storage/src/worktrees.rs` | popsicle 建的 worktree 与唯一写入者（登记库格式 4） | implemented（PDR-023）|
| `crates/storage/src/topics.rs` | 议题、成员与 issue 先后的行类型；表在 `sqlite.rs`，操作在 `ops.rs` | implemented（PDR-030）|
| `crates/cli-ux/src/product_map.rs` | 产品地图：`intent symbols` 与验收记录合成能力、承诺、规则、子句证据与生命周期；结论与证据是否适用分开；能力的次序照产品声明；从 `*.intent.bind.toml` 读规则调用的实现入口 | implemented（PDR-024、PDR-032、PDR-034）|
| `crates/cli-ux/src/spec_changes.rs` `groups` | 规格变更按影响分组，文字与网页共用 | implemented（PDR-024）|
| `ui/src/pages/specs/` | 产品：产品与能力卡片（默认）、表格与搜索、目录与证据、决策记录、任务、源码、状态、推演、规格变更 | implemented（PDR-024、PDR-026、PDR-031）|
| `ui/src/pages/{Topics,Packs}.tsx` | 议题与下一步、技能包 | implemented（PDR-024）|
| `ui/src/pages/machines/` | 机器表与队列表，侧栏看详情、操作与日志 | implemented（PDR-031）|
| `ui/src/lib/ssh.ts`、`ui/src/hooks/useSshLook.ts`、`ui/src/pages/machines/Ssh*.tsx` | SSH 机器与它的任务：只读侧栏、看不到的原因、后台再看 | implemented（PDR-037）|
| `ui/src/pages/{Home,Runs}.tsx` · `ui/src/pages/issues/` | 首页总览、Runs 阶段进度、Issues 分组列表与看板 | implemented（PDR-031）|
| `crates/cli-ux/src/board.rs` | 每个 issue 在看板上的列与它在等谁；依据待办、议题与先后 | implemented（PDR-031）|
| `crates/cli-ux/src/specs.rs` | 跨产品搜索规格；来源编号对应的决策记录 | implemented（PDR-031）|
| `ui/src/components/ui/` · `ui/src/index.css` · `ui/DESIGN.md` | shadcn/ui（Base UI）组件源码、设计变量（浅色与深色）、界面规范 | implemented（ADR-047）|
| `ui/eslint.config.js` · `ui/scripts/check-contrast.mjs` | `npm run lint`：代码规则与文字对比度 | implemented（ADR-047）|
| `crates/cli-ux/src/github.rs` | 经 `gh` 访问 GitHub 的最小接口 `Host`；不保存凭据 | implemented（PDR-025）|
| `crates/cli-ux/src/external.rs` | `check run` 的结果清单、外部结果的核对与留存、委托 | implemented（PDR-025）|
| `crates/cli-ux/src/mainline.rs` | 默认分支各项检查的健康与归因、PR 的合并建议 | implemented（PDR-025）|
| `crates/cli-ux/src/check_cli.rs` | `check run | delegate | results` 命令 | implemented（PDR-025）|
| `.github/workflows/delegate.yml` | 本仓库的委托工作流 | implemented（PDR-025）|
| `crates/cli-ux/src/decisions.rs` | 待答问题与决定（状态目录文件，随团队同步）；未决定时挡住关联的 issue | implemented（PDR-026）|
| `crates/cli-ux/src/events.rs` | `popsicle events`：事实第一次被看到，本机递增序号 | implemented（PDR-026）|
| `crates/cli-ux/src/wrapup.rs` | `popsicle wrapup`：收尾核对与独立复查；`gather` 收集一次交付的全部事实 | implemented（PDR-026、PDR-032）|
| `crates/cli-ux/src/traces.rs` | 推演与回放工件：判定、按产品汇总（回放按检查各自列出），不并入子句证据 | implemented（PDR-026、PDR-036）|
| `crates/cli-ux/src/coordination_cli.rs` | `decision`、`events`、`wrapup` 命令 | implemented（PDR-026）|
| `ui/src/pages/Decisions.tsx` | 决定 | implemented（PDR-026）|
| `crates/cli-ux/src/metrics.rs` | 度量：执行、排队、首次通过、返工与不稳定、重复、沿用、分摊时间、技能包按内容摘要对照 | implemented（PDR-027、PDR-035、ADR-050）|
| `crates/cli-ux/src/problem.rs` | 问题材料的脱敏与写出；不发送 | implemented（PDR-027）|
| `crates/cli-ux/src/metrics_cli.rs` | `metrics`、`problem` 命令 | implemented（PDR-027）|
| `crates/storage/src/remote/held.rs`、`client.rs` | 团队服务端回答的本地副本（按数据版本）、同进程共用一次核对、同一问题只问一次 | implemented（PDR-029）|
| `crates/cli-ux/src/merge.rs` | 待答问题按内容合并；同一处改得不同才算冲突 | implemented（PDR-029、PDR-030）|
| `crates/cli-ux/src/cache.rs` | `popsicle cache`：本机存储与清理 | implemented（PDR-029）|
| `crates/cli-ux/src/reason.rs` | 等待原因的代码与参数，网页按语言显示 | implemented（PDR-029）|
| `ui/src/pages/Metrics.tsx` | 度量与技能包对照 | implemented（PDR-027）|
| `crates/cli-ux/src/check_reuse.rs` · `crates/cli-ux/src/gate.rs` `eval_check` | 门禁结果按提交复用：检查指纹、`scope` 单位、在全部 `runs/*.evidence.json` 里找可沿用的结果、按状态目录定位证据；执行前后核对 `HEAD` 与工作区；`environment` 输出或执行机器相同才沿用；`misfits` / `Judge` 用同样的条件判断一份旧证据适不适用于现在 | implemented（PDR-015、PDR-017、PDR-032）|
| `crates/storage/src/machines.rs` | 机器登记库 `$POPSICLE_HOME/machines.db`：身份、资源观察、管理状态、项目关联；`refusals` 是唯一的可用判定 | implemented（ADR-044）|
| `crates/cli-ux/src/machine.rs` | `popsicle machine …` 与 `/v1/machines` 的共同实现、JSON 与文字展示 | implemented（ADR-044）|
| `crates/storage/src/ssh_machines.rs` | `$POPSICLE_HOME/ssh-machines.db`：SSH 别名、确认过的身份、最近一次快照与看不到的原因；只用来展示，与登记库分开 | implemented（PDR-037）|
| `crates/cli-ux/src/snapshot.rs` | `popsicle machine snapshot`：被看的一端，只读登记库，只说自己，别的项目只给数目；两端共用的协议类型与清洗；隐藏的明细计入数目 | implemented（PDR-037、PDR-038）|
| `crates/cli-ux/src/ssh_view.rs` | 看的一端：用系统 `ssh` 取快照、限时、归类原因、核对身份；`machine list`、`queue list`、`/v1/machines`、`/v1/queue` 里的 `ssh_machines` | implemented（PDR-037）|
| `intent-coder/pipelines/*.pipeline.yaml` | 域前缀 canonical pipeline 定义 | cutover-done（ADR-029）|
| `products/cli-ux/decisions/adr/ADR-029-pipeline-naming-taxonomy.md` | Pipeline 命名 taxonomy cutover | Accepted |
| `products/cli-ux/decisions/adr/ADR-030-pipeline-name-backfill.md` | backfill CLI + 活文档清理 | Accepted |
| `products/cli-ux/decisions/adr/ADR-031-self-host-only-backend-c2.md` | SQLite-only + C2 脱离 submodule | Accepted |
| `crates/cli-ux` 会话/认领/worktree 命令面 | `session` / `pipeline claim` / `issue start --worktree` | spec（ADR-035）|
| `crates/api-spec/` | OpenAPI v1 + HTTP 黑盒一致性测试（默认自起 daemon，可指向任意实现） | cutover-done（ADR-040）|
| `popsicle serve` / `--server` / Web UI | 本地 daemon（只绑 127.0.0.1，Bearer 令牌 + Host/Origin 校验，请求经 CLI 同一 `run_command`；`crates/cli-ux/src/serve/`）+ 浏览器 UI（`ui/` 内嵌，`serve/web.rs`；`ui/src/lib/api.ts` 传输层） | cutover-done（ADR-038、ADR-040）|
| `ui/src/app/` · `ui/src/pages/` | 网页 UI 第二版：History API 路由、workspace 切换器（`/v1/views/workspaces`）、⌘K、首页待办（`/v1/views/inbox`）与动态、Runs 阶段时间线、Issues 列表与预览、规约、设置 | cutover-done（ADR-041）|
| `products/cli-ux/proposals/proposed/RFC-0001-collaboration-multisession.md` | 协作与多会话 RFC | Proposed |

> 由 rfc-writer 写到 RFC 文档的 "ARCHITECTURE.md 增量" 章节，再在 RFC 接受时合并到本表。

## Contracts

`intents/contracts.intent` 持有跨模块 API 契约的形式化描述。任何 `crates/<name>/` 下
的 trait/struct 改动若影响 contracts，必须先走 ADR → 解锁 contracts → intent-spec-writer
收紧 → `intent check` 通过。

## Open Decisions

- Storage-backed SQLite workspace → **PROJ-11**（Phase 2）；TSV Phase 1 done（ADR-010）。
- 协作与多会话（RFC-0001 / ADR-033–039，PROJ-97 spec）：存储行级事务、状态外移工作目录、
  会话/认领/worktree、写入范围与晋升顺序、`popsicle context`、HTTP API v1 + 本地 daemon +
  Web UI（Supersedes ADR-015）、团队服务端（`popsicle-team`）。交付 issue 见设计文档 §10。

---

> 本文件骨架；任何实质内容必须由 RFC（rfc-writer）+ ADR（adr-writer）固化后才能进。
> 修订本文件遵循 [`docs/CHARTER.md`](../../docs/CHARTER.md) 第 3 条铁律：必须引用 Decision ID。
