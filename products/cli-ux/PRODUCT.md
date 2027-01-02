# Product: cli-ux

> **Layer**: L2（用户可见行为）
> **Audience**: PM、销售、客户成功、AI Copilot
> **Status**: cutover-done + 多项目/UI/安装脚本 + 工作流画像/健康仪表盘（ADR-014–022、ADR-027 Accepted 2026-06-23）
> **Last-Updated**: 2027-01-02
> **Last-Decision-Ref**: PDR-038（没有详情的任务按来源计数）

## 一行用途

把 IDD runtime/artifact 暴露成 agent-friendly 命令行。

## 用户视角的入口（实现面 = 宣传面，ADR-011）

- `popsicle init` / `doctor`：准备 workspace 并校验二进制/工作区来源。
- `popsicle issue` / `pipeline`：完整生命周期（create/list/show/start/**close** · status/next/stage complete）；issue 类型默认管线全部 bundled（含最小 `fix-regression` 模板，ADR-012）；`--tasks` 关联 task、`--scope` 声明写入范围（ADR-036）；`stage complete` 还核对技能声明的落盘产物（`lands_at`，PDR 写进 `decisions/pdr/`、RFC 写进 `proposals/`、ADR 写进 `decisions/adr/`，须由本 run 写入，PDR-014）；检查声明 `reuse: same-commit` 时沿用同一提交、等价环境里已通过的结果并写明来源，`--no-reuse` 强制重跑（PDR-015、PDR-017）。
- **工作流画像**（`workflow.profile` in `project.yaml`）：`daily-dev` / `migration` / `pm-spec-only` / `opc-full` 切换默认 pipeline 与审批模式（ADR-022）。
- **网页 UI**（`popsicle ui`，PDR-009 / ADR-041 / PDR-029 / PDR-031）：首页是项目总览（待我处理、进行中与阶段、接下来做什么；构建机、主干、最近一次验收、会话与动态）；Issues 分组列表与看板；Runs 阶段进度；规格按目录阅读，可搜索、可打开来源决策；机器与队列用表格比较，直接读日志；⌘K 跳转与搜索；浅色与深色；workspace 切换器自动列出本机全部 workspace。网页里监控与审批，审批与 CLI `--confirm` 同一命令。
- `popsicle machine`：登记本机，让多个项目关联同一台机器；查看资源、管理状态与能否接单的全部原因；暂停 / 恢复 / 停用（PDR-016）。
- `popsicle machine add --ssh <别名>`：登记一次后，机器页、`machine list` 与 `queue list` 同时列出本机与 SSH 开发机；按需连接、只读、看不到时写明原因与最近一次成功的时间；不派单，也不当证据（PDR-037）。
- `popsicle product changes`：把规格改了什么写成可放进 PR 的文字；门禁记录写明验收子句通过、未触发、待人工、没有证据各多少（PDR-018）。
- `popsicle queue`：检查在后台按固定提交执行，断开会话不停；查看等待原因、取消、重试（PDR-020）；清单写明没列出多少，`queue log` 读日志（PDR-031）。
- `popsicle pack` / `pipeline read` / `issue edit`：技能包统一安装与选择、run 锁定版本；工作单直接给当前步骤正文；更正 issue（PDR-021）。
- `popsicle next` / `topic` / `issue depend` / `worktree`：现在做什么、几个 issue 一次交付与合验、先后、目录写入权（PDR-023）；议题存在状态库里，没关闭就能追加 issue，只有一个 worktree（PDR-030）。
- `popsicle product map`：产品承诺了什么、哪些验过；网页同一份数据，另有议题、机器与队列、技能包、规格变更页面（PDR-024）。
- `popsicle mainline` / `check run | delegate | results`：主干健康与合并顺序；让 GitHub 跑一项检查并核对来源后采用（PDR-025）。
- `popsicle decision` / `events` / `wrapup` / `product traces`：等谁决定、发生了什么、交付真的结束没有、反例与回放（PDR-026）。
- `popsicle metrics` / `metrics packs` / `problem`：时间花在哪、同类 run 的版本对照、脱敏的问题材料（PDR-027）。
- `popsicle cache`：本机存了什么、哪些能清；清理只删能重新生成且没人在用的（PDR-029）。
- `popsicle doc`：生产、召回与**校验** stage artifact（create/list/show/**check**——frontmatter/实文/占位符/checkbox）。
- `popsicle tool run intent-validate`：Z3 intent 校验（仓库内严格解析）。
- `popsicle admin checkpoint`：合并状态库 WAL（复制状态目录前）。
- `popsicle guide <commands|pipelines|skills>`：完整命令参考、pipeline 与技能目录，由二进制按当前版本输出；`AGENTS.md` 只保留工作流规则，受管区块由单一模板生成（PDR-010）。
- 全命令支持 `--format json`；错误同样 JSON 化并携带 actionable next-step；`failed` 响应统一非零退出。

**Deferred**（不在 help 宣传，调用返回结构化 `deferred` 错误）：`module` / `skill` /
`spec` / `namespace` / `prompt` / `git` / `memory` / `context` / `registry` /
`completions` — 永久去留待逐个 PDR 修订。**Removed**：`checklist` / `item` / `sync`。

## Tasks Catalog

> 5 个旅程阶段的入口（v0.2 任务图）。具体 task 文件由 prd-writer 写到 `tasks/<stage>/` 下。

- [Onboarding](tasks/onboarding/) — 初始化、从 Release 安装、UI 选项目、嵌入 intent-coder、**工作流帮助**、**工作目录 workspace_id**（6 task）
- [Daily-Ops](tasks/daily-ops/) — 创建 issue/run、doc、stage 推进、多项目切换、**多会话并行**、**进度上下文**、**团队模式（两台机器共享 workspace）**、**阶段产物落盘核对**、**门禁结果按提交复用**、**搜索规则并读来源**、**看板与总览**、**交付状态与证据适用性**、**从能力看到实现**（36 task）
- [Troubleshooting](tasks/troubleshooting/) — guard/lock/not-found 错误诊断、**查清为什么看不到开发机**（6 task）
- [Admin](tasks/admin/) — 低频维护命令、**登记机器并让项目共用**、**暂停 / 恢复接单**、**查看与清理本机缓存**、**看机器负载与检查日志**、**在本机看清 SSH 开发机**（10 task）
- [Lifecycle](tasks/lifecycle/) — 旧命令裁剪与迁出确认、自举 provenance、大增量 pipeline（3 task）

详见 [`tasks/README.md`](tasks/README.md)。

## Intents Catalog

- [`intents/product.intent`](intents/product.intent) — 产品名、摘要、能力的次序与说明（PDR-034）
- [`intents/acceptance.intent`](intents/acceptance.intent) — 命令树 + 多项目/UI/模块验收（12 block，PDR-001/002/003）
- [`intents/invariants.intent`](intents/invariants.intent) — CLI shell 自然律（`RenderTopLevelHelp` verified）
- [`intents/contracts.intent`](intents/contracts.intent) — CLI shell 对 runtime/artifact/storage 的端口契约（ADR-007 Accepted）
- [`intents/collaboration.intent`](intents/collaboration.intent) — 协作与多会话不变量 I1–I11（PDR-008 / ADR-033–039）
- [`intents/machine.intent`](intents/machine.intent) — 机器登记、管理状态与项目使用（PDR-016 / ADR-044）
- [`intents/ssh-view.intent`](intents/ssh-view.intent) — 在本机查看 SSH 机器：登记、更新与过期、身份确认、只读快照、显示范围（PDR-037、PDR-038）
- [`intents/artifacts.intent`](intents/artifacts.intent) — 读取 intent-lang 工件：验收结论与规格变更（PDR-018）
- [`intents/queue.intent`](intents/queue.intent) — 后台检查任务、尝试与结果，队列清单与日志（PDR-020、PDR-031）
- [`intents/pack.intent`](intents/pack.intent) — 技能包锁定、工作单下发、issue 更正（PDR-021）
- [`intents/quality.intent`](intents/quality.intent) — 红灯、转绿与覆盖变化，失败的来源（PDR-022、PDR-033）
- [`intents/topic.intent`](intents/topic.intent) — 议题、依赖、工作目录单写与合验，看板的列，没有剩余工作的含义（PDR-023、PDR-031、PDR-032）
- [`intents/map.intent`](intents/map.intent) — 产品地图、规格变更的展示，搜索与来源，证据是否适用，能力的次序与实现（PDR-024、PDR-031、PDR-032、PDR-034）
- [`intents/external.intent`](intents/external.intent) — 主干观测、外部证据与合并建议（PDR-025）
- [`intents/coordination.intent`](intents/coordination.intent) — 决定、事件、交付状态、收尾与反例回放（PDR-026、PDR-032、PDR-036）
- [`intents/metrics.intent`](intents/metrics.intent) — 研发度量、技能包对照与问题材料（PDR-027、PDR-035）
- [`intents/team.intent`](intents/team.intent) — 团队模式的本地副本、共享记录合并、本机缓存（PDR-029）

## Committed Roadmap

- PDR-001：命令树重组，legacy 22 命令分为 preserve/redesign/drop/defer。**其 preserve 清单已被 ADR-011 二次裁决修订**（17 preserve → 7 implemented + 10 deferred）。
- ADR-007：`crates/cli-ux` 只做 IO shell，依赖 `skill-runtime` / `artifact-system` / `storage`。
- ADR-008：`crates/cli-ux` binary `popsicle` 切为 semantic shell 主路径，不追求 legacy byte parity。
- ADR-010：self-host Phase 1（TSV workspace + IDD workflow + doctor provenance）。
- ADR-011：命令面对齐——help 收敛到实现面、`--format json` 全局化、工具解析仓库内严格化、根 AGENTS.md 与实现面绑定。
- ADR-012：可用性闭环——`doc check` / `issue close` 落地、默认管线 bundled 化（D-101）+ 模板自愈、smoke 隔离与残留清理（O-102）。
- ADR-013 / ADR-033 / ADR-034：SQLite 存储——状态库、阶段进度、门禁证据、阶段文档、观测数据都在工作目录 `$POPSICLE_HOME/workspaces/<workspace_id>/`（`workspace_id` 来自 `.popsicle/project.yaml`，同一仓库的所有检出与 worktree 共享）；WAL，每个命令一个事务，写操作 `BEGIN IMMEDIATE`；新 run 号为 ULID；`init --new-id`、`admin checkpoint`、`project remove --purge`；doctor 报告 `workspace_id`、`state_path`。PROJ-11 / PROJ-62 关闭。
- ADR-014：DevOps 工具链迁移——Makefile（check/golden/intent）、install.sh（裁剪 UI/completions）、pre-commit hook、CI/Release workflows（纯 Rust 矩阵）；fmt/clippy 欠账清零。
- ADR-038：网页 UI（`ui/` 构建产物内嵌于 CLI，由 `popsicle serve` 提供）——`popsicle ui` 复用或启动 daemon 并打开浏览器；页面经 HTTP API v1 与 `/v1/ws` 读写；总览首页（进度报告：进行中 run、最近关闭、遗留项、最近验收）、Issues 默认按状态分组；活跃会话页（认领、心跳、worktree）与按会话/run/技能的观测统计；项目切换器 + MRU 桥接 `global.json`。（supersedes ADR-015、ADR-016）
- ADR-018：UI modern layout — collapsible sidebar、breadcrumb、Issues/Pipeline/Products master-detail split（≥1100px）；D-701 美学 divergence。
- ADR-038 / ADR-040：`popsicle serve` 本地 HTTP API v1（只绑 127.0.0.1、令牌 + Host/Origin 校验、请求走 CLI 同一命令分发、`/v1/ws` 变更事件）、全局 `--server <url>` 客户端模式、`crates/api-spec`（OpenAPI + 可指向任意实现的一致性测试）。
- ADR-017：intent-coder 编译期嵌入；存放与选择见 PDR-021。
- PDR-003：多项目注册表、UI shell、嵌入模块的 retro task/intent（PROJ-35）；安装改为 Release 归档 + `scripts/install.sh`（PDR-011）。
- ADR-020：`workflow.approval_mode`、默认产品、`agent.language` 驱动 UI/CLI i18n（PROJ-39）。
- ADR-021：Issue `product_id` 用户面字段，`--product` CLI/UI（PROJ-38）。
- PDR-008：协作与多会话——个人版开源（MIT）/ 团队版商业（`popsicle-team` 私有仓库）；双仓库、一套 API 两种实现；状态外移到 `~/.popsicle/workspaces/<workspace_id>/`；会话/阶段认领/worktree；`popsicle context` 生成项目进度；网页 UI（`ui/` 经 `popsicle serve` 提供）；个人版单机、不做向前兼容（PROJ-97，ADR-033–039）。
- PDR-013 / ADR-042：团队模式——引擎留在客户端（门禁在本机 checkout 跑且可信），服务端（`popsicle-team`，SQLite，每 workspace 一库）托管状态库与阶段文档/证据；存储操作清单单一来源、远程事务（BEGIN IMMEDIATE + 30 秒租约）、表结构版本必须一致、状态文件按基线 sha 同步并报冲突；`popsicle team connect/status/resolve/disconnect`；不可达即报错（PROJ-124）。
- PDR-014：阶段完成只认引擎能检查的判据——技能 `artifacts[].lands_at` 声明必须落进 `products/` 的产物（PDR、RFC、ADR），`stage complete` 核对有匹配路径且由本 run 改动的文件；删除引擎从不读取的 `hooks`、自评质量分与只能自勾的清单项；代拟的用户输入须标注；AGENTS.md 区块写明 delegate-dangerous 边界与遇阻处理（PROJ-4）。
- PDR-015：门禁结果按提交复用——检查声明 `reuse: same-commit` 后，同一提交、同一检查配置、工作区干净且证据完好时，`stage complete` 沿用别的 run 真正执行并通过的结果，记录写明来源；`scope` 命令按单位判断覆盖；`--no-reuse` 强制重跑；红灯检查不沿用（PROJ-10）。
- PDR-016 / ADR-044：通用机器管理——机器统一登记在 `$POPSICLE_HOME/machines.db`，项目按 `workspace_id` 关联使用；标识固定、显示名可改；静态信息、动态观察、管理状态、使用范围分开；能否接单给出全部原因；每台机器是自己记录的权威，团队存储协议不变（PROJ-13）。
- PDR-017：复用门禁结果前核对执行环境——检查用 `environment` 命令打印工具版本与平台，输出相同才沿用；没有声明时只沿用同一台机器执行的结果；范围不明的失败挡住全部单位（部分取代 PDR-015，PROJ-15）。
- PDR-018：识别 intent-lang 工件版本——检查记录写明子句通过、未触发、待人工、没有证据、未知各多少，不支持的版本不放行；`product changes` 给出可放进 PR 的规格变更对照（PROJ-17）。
- PDR-019：构建资源——机器声明角色、工具与名额，检查声明需求与成本；执行器是通道，资源池只选机器；同一台机器一份预算，在一个事务里分配，不满足时给出全部原因（PROJ-19）。
- PDR-020：后台检查与本机队列——检查写 `background: true` 后按固定提交在专用检出里执行，先来先跑、共用一份名额；断开会话不停，调度进程重启先对账，结果只写一次、只证明它跑过的提交；不接管 GitHub 工作流（PROJ-21）。
- PDR-021：技能包与工作单——包在 `$POPSICLE_HOME/packs/` 统一安装、多版本保存，issue / 项目选择，run 开始时锁定版本与摘要；缺包或内容不符报错；`pipeline next` 直接给当前步骤正文；`issue edit` 更正描述，列表输出数组（PROJ-23）。
- PDR-022：质量门禁——交付流水线先过 `red` 阶段，引擎按子句判定红灯，验收时核对当初红的子句已转绿；覆盖按需求文件与祖先提交上的基线逐条对比，`coverage: no-loss` 时变差即拦下；popsicle 自己的关键规则有真实验收（PROJ-25）。
- PDR-023：议题交付——议题聚合 issue，共用 worktree、分支与 PR；依赖是硬约束，`popsicle next` 回答做什么、等谁或没有了；引擎建的目录一次只有一个 issue 写，接手后旧工作单失效；成员待合验，议题在最终提交上只合验一次，一个不过谁都不完成，失败按子句退回（PROJ-27）。
- PDR-024：自有界面——产品 → 能力 → 承诺 → 规则与证据，数据来自 `intent symbols`，没有证据单独显示；议题、机器与队列、技能包、规格变更各有页面，只调用已有命令与 API（PROJ-29）。
- PDR-025：主干与外部证据——`popsicle mainline` 只读观测默认分支与 PR，区间里只有一次合并才归因；外部结果默认不信任，项目为检查声明工作流后，来源、提交、配置与文件都对得上才采用；可委托 GitHub 执行，直接远端调度推迟（PROJ-31）。
- PDR-026：协作与收尾——待答问题独立记录并挡住关联的 issue；`popsicle events` 按序号续读；`popsicle wrapup` 核对真实 PR、未提交改动、权限与复查；推演、回放与验收是三种分开的证据（PROJ-33）。
- PDR-027：研发度量——`popsicle metrics` 汇总执行、排队、首次通过、返工、不稳定、重复、沿用、分摊时间、合并未收尾与可能漏检，每个比率带分母；`metrics packs` 只比同类且样本够的；`popsicle problem` 写出脱敏材料，不发送（PROJ-35）。
- PDR-028：升级前开的、没有锁的 run 按开始时记下的阶段继续，新增的阶段不加进去；找不到同名阶段时报错（PROJ-38）。
- PDR-032：交付状态与证据适用性——`next`、`wrapup`、议题与首页共用一个判断，合验之后有新提交就是待重新合验；远端事实取上次问到的，问不到不算好；`workflow.delivery` 声明项目怎样算交付；结论与证据是否适用分开，旧提交上通过的显示为“曾经成立”。
- PDR-033：红灯只认观察到的行为违反——子句的失败分违反、没跑成、来源不明三种；准备或绑定出错、旧报告的 `failed` 都不算红灯，要重跑；需要写得出失败来源的 intent-lang（尚未发布）。
- PDR-034：产品地图默认是能力卡片——次序照产品声明，能力、承诺、规则一路看到实现与证据；推演另有入口；看板空列收窄；每个标签页记自己的项目。
- PDR-035：技能包按内容摘要对照——同名同版本、内容不同分成两组；仓库里的内容与历史未知各自单列，不参与对照。
- PDR-036：同一份反例的回放按检查各自列出；推演与回放不用绿色，去掉规则后的反例不算现行需求的缺陷。
- PDR-037：在本机统一查看 SSH 开发机与队列——登记与快照在 `$POPSICLE_HOME/ssh-machines.db`，与登记库、团队同步分开；远端用固定的只读快照命令答话，只说自己，其它项目只给数目；断线保留旧内容并标为过期，身份变化要用户确认。
- PDR-038：SSH 机器上没有详情的任务按来源写明在跑与排队数，网页与命令行一致；本机范围缩小时明细隐藏、计入这个数目；本机有的项目只是显示范围，不是查看权限。
- ADR-045：0.13 版本线——团队存储协议与 0.12 相同，固定 intent-lang 0.6.0，技能包 0.9.0（PROJ-37）。
- ADR-046：0.14 版本线——存储契约改变，团队服务端与客户端一起升级；技能包 0.10.0（PROJ-45；0.14.1 修复 `issue show` 的文字输出，PROJ-46）。
- ADR-053：0.15 版本线——红灯要有失败来源，需要比 0.6.0 新的 intent-lang；存储契约不变，但团队的客户端要一起升级；技能包 0.11.0。
- ADR-054：`make regression` 取代 `make golden`——重写期的对照脚本去掉重复与空转的，`make check` 之外的检查并成 6 个脚本。
- ADR-055：固定 intent-lang 0.7.0，它的报告写明子句为什么没过，`red` 阶段要用它；随包技能同步。

## Open Questions
- `sync` 不进 IDD 主路径；是否 hibernate 或独立 product 另开 PDR。

---

> 修订本文件遵循 [`docs/CHARTER.md`](../../docs/CHARTER.md) 第 3 条铁律：必须引用 Decision ID。
