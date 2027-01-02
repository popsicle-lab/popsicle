# cli-ux — Tasks 索引

> **Status**: 新增 T-CU-0062 / T-CU-0063（PDR-037）；「任务数」按目录实数刷新，「已实施」列待逐个 task 核对
> **Last-Updated**: 2027-01-02

5 个固定旅程阶段。**缺一不可，也不允许第 6 个**（intent-coder/skills/prd-writer/references/task-organization.md）。

| 旅程阶段 | 任务数 | 已实施 | 健康度 |
|---|---|---|---|
| `onboarding/` | 6 | 6 | 🟡 T-CU-0020 spec-ready |
| `daily-ops/` | 36 | 7 | 🟡 T-CU-0019/0021 spec-ready |
| `troubleshooting/` | 6 | 1 | 🟢 implemented |
| `admin/` | 10 | 3 | 🟢 implemented |
| `lifecycle/` | 3 | 3 | 🟢 implemented |

## Task 清单（PDR-001）

| Task | 旅程 | 标题 | acceptance/invariant |
|---|---|---|---|
| T-CU-0001 | onboarding | 第一次初始化 popsicle-new 并看到下一步 | InitShowsNextStep |
| T-CU-0002 | daily-ops | 创建 issue 并启动 pipeline run | IssueStartCreatesRun |
| T-CU-0003 | daily-ops | 创建/查看/校验 stage 文档 | DocCommandWritesArtifact |
| T-CU-0004 | daily-ops | 查询 pipeline 状态并推进 stage | StageAdvanceReflectsState |
| T-CU-0005 | troubleshooting | guard/lock/not-found 错误可诊断 | ErrorsAreActionable |
| T-CU-0006 | admin | 执行低频 admin 维护命令 | AdminCommandsAreExplicit |
| T-CU-0007 | lifecycle | 确认旧命令 disposition | RemovedCommandsStayRemoved |
| T-CU-0008 | lifecycle | 自举运行 workflow 并确认 binary provenance | SelfHostedWorkflowSmokePasses / BinaryProvenanceVisible |
| T-CU-0009 | daily-ops | 在多个已注册项目之间切换 | ProjectRegistryOverridesWorkspace |
| T-CU-0010 | onboarding | 网页里切到本机任一 workspace，不用输入路径 | WorkspaceSwitcherListsLocalWorkspaces / UiProjectOpenPersistsRecents |
| T-CU-0011 | onboarding | 全新目录 init 后获得 intent-coder 模块 | InitInstallsEmbeddedIntentCoder |
| T-CU-0012 | onboarding | 从 GitHub Release 安装 popsicle 与 intent | ReleaseInstallExposesCli |
| T-CU-0013 | onboarding | 配置本项目 Agent 偏好 | ADR-019 / project.yaml |
| T-CU-0015 | daily-ops | 维护 Issue 与 Task 关联（issue link） | IssueTaskLinksMutable |
| T-CU-0016 | daily-ops | 工程画像（PROJECT_CONTEXT）与 weekly 健康巡检 | WeeklyHealthCheckPipeline / AgentContextIncludesProjectContext |
| T-CU-0018 | lifecycle | 为大增量能力选用 feature-arch-spec pipeline 并完成 bundled 安装 | ADR-030 |
| T-CU-0019 | daily-ops | 同机多会话并行推进 Issue（会话、阶段认领、worktree） | CollabI1–I5（collaboration.intent） |
| T-CU-0020 | onboarding | 状态移到本机工作目录（workspace_id） | CollabI8 / CollabI9 |
| T-CU-0021 | daily-ops | 生成项目进度上下文（popsicle context / run note） | CollabI10 |
| T-CU-0022 | daily-ops | 本地 HTTP API、`popsicle ui` 与 `--server` | CollabI12DaemonListensOnLoopbackOnly / CollabI13ApiMatchesCli |
| T-CU-0023 | daily-ops | 在网页首页处理需要我的事项（待办与审批） | InboxListsActionableItems / WebApprovalGoesThroughStageComplete |
| T-CU-0024 | daily-ops | 用 popsicle guide 查命令、pipeline 与技能目录 | GuideServesReferenceFromBinary / AgentsMdManagedRegionSynced |
| T-CU-0025 | daily-ops | 两台机器同时推进同一个 workspace（团队模式） | CollabI14–I18（collaboration.intent） |
| T-CU-0026 | daily-ops | 完成 prd / rfc / adr 阶段时核对产物已落到 products/ | StageCompleteRequiresLandedArtifacts |
| T-CU-0027 | daily-ops | 同一提交已经验过时沿用那次的门禁结果 | ReuseCheckResultOnSameCommit |
| T-CU-0028 | admin | 把本机登记成一台机器，让几个项目共用 | RegisterMachine / RenameMachine / OfferMachineToProject（machine.intent） |
| T-CU-0029 | admin | 暂停本机接单，再恢复 | PauseMachine / ResumeMachine / RetireMachine（machine.intent） |
| T-CU-0030 | daily-ops | 看懂一次验收到底验了什么 | AcceptCheckNeedsKnownReport / ReportUnprovenClauses（artifacts.intent） |
| T-CU-0031 | daily-ops | 把规格改了什么写进 PR | DescribeSpecChanges（artifacts.intent） |
| T-CU-0032 | admin | 说明这台机器能跑什么、同时跑多少 | ReserveMachine / ReleaseReservation（machine.intent） |
| T-CU-0033 | daily-ops | 让检查在后台跑，断开会话也不停 | SubmitCheck / StartAttempt / FinishAttempt / ProveWithJobResult（queue.intent） |
| T-CU-0034 | troubleshooting | 查清检查为什么没跑、为什么失败，再取消或重试 | ReconcileAttempt / CancelJob（queue.intent） |
| T-CU-0035 | admin | 统一安装、选择和升级技能包 | LockPack / OpenLockedPack / RemovePack（pack.intent） |
| T-CU-0036 | daily-ops | 照工作单做完当前这一步 | DeliverStep（pack.intent） |
| T-CU-0037 | daily-ops | 更正一个 issue 写错的内容 | EditIssue（pack.intent） |
| T-CU-0038 | daily-ops | 先看到验收变红，再看到同一条规则变绿 | ReadClauseFailure / ProveRed / ConfirmGreen（quality.intent） |
| T-CU-0039 | daily-ops | 看出这次改动让哪些规则不再被验证 | ReportCoverageChange / AcceptCoverage（quality.intent） |
| T-CU-0040 | daily-ops | 把几个 issue 合成一次交付 | TakeDirectory / DeliverFromDirectory（topic.intent） |
| T-CU-0041 | daily-ops | 问现在该做哪个 | AddDependency / StartIssue / OfferNext / AnswerNothingLeft（topic.intent） |
| T-CU-0042 | daily-ops | 让整个议题只合验一次 | VerifyTopic / CompleteMember（topic.intent） |
| T-CU-0043 | daily-ops | 看出产品承诺了什么、哪些验过 | ShowClause / SummarizeRules / PlaceRules / ListCapabilities（map.intent） |
| T-CU-0044 | daily-ops | 评审这次规格变更影响谁 | GroupSpecChanges（map.intent） |
| T-CU-0045 | troubleshooting | 看出主干什么时候变坏、是哪次合并 | BlameMerge（external.intent） |
| T-CU-0046 | daily-ops | 让 GitHub 跑一项检查，并用它的结果 | AcceptExternalResult / DelegateCheck（external.intent） |
| T-CU-0047 | daily-ops | 决定先合并哪个 PR | SuggestMerge（external.intent） |
| T-CU-0048 | daily-ops | 把要人决定的问题留到有答案 | AnswerDecision / ShelveDecision / WorkOnIssue（coordination.intent） |
| T-CU-0049 | daily-ops | 让工具接着发生的事往下做 | ReportEvent（coordination.intent） |
| T-CU-0050 | daily-ops | 确认这次交付真的结束了 | CountReview / FinishDelivery（coordination.intent） |
| T-CU-0051 | troubleshooting | 看多步操作怎么走到坏结果 | AcceptTraces / ListReplays（coordination.intent） |
| T-CU-0052 | admin | 看时间花在哪、多少是白跑 | TallyChecks / RateFirstPass / ClassifyRetry（metrics.intent） |
| T-CU-0053 | admin | 看换了技能包版本之后有没有变化 | GroupRunsByPack / ComparePacks（metrics.intent） |
| T-CU-0054 | troubleshooting | 把工具的问题整理给上游 | PrepareProblem（metrics.intent） |
| T-CU-0055 | admin | 看 popsicle 在本机存了什么，清掉不用的 | CleanStored（team.intent） |
| T-CU-0056 | admin | 看出哪台构建机忙、检查的日志说了什么 | ListJobs / ReadLog（queue.intent） |
| T-CU-0057 | daily-ops | 按关键字找到规则，并读到它的来源 | FindInSpecs / OpenSource（map.intent） |
| T-CU-0058 | daily-ops | 一眼看出各项工作走到哪一步 | PlaceIssue（topic.intent） |
| T-CU-0059 | daily-ops | 看出这次交付停在哪一步、下一步是什么 | PlaceDelivery（coordination.intent） |
| T-CU-0060 | daily-ops | 分得清现在成立，还是以前验过 | JudgeEvidence / ShowClause / SummarizeRules（map.intent） |
| T-CU-0061 | daily-ops | 从一个能力看到它的规则、实现和证据 | NameImplementation（map.intent） |
| T-CU-0062 | admin | 在本机一处看清 SSH 开发机和它的队列 | AddSshMachine / RemoveSshMachine / ShareJobs / AnswerSnapshot / ShowKeptJobs（ssh-view.intent） |
| T-CU-0063 | troubleshooting | 查清为什么看不到开发机，并让它恢复 | LookAtSshMachine / ConfirmSshMachine / ShowKeptJobs（ssh-view.intent） |

## 命名约定

task 文件命名：`<旅程阶段>/<动词-名词-短语>.md`（小写连字符）。
每个 task 文件**必须**带 YAML frontmatter（id / acceptance refs / intent refs）——见 prd-writer 模板。

## Roadmap 增强（PROJ-42，retro — 无新 task 文件）

| 优先级 | 能力 | 主要落点 | 关联 task |
|:---:|---|---|:---:|
| P1 | `workflow_profile` | `project_config.rs` · Settings / Issue 向导 | 扩展 T-CU-0013 |
| P2 | Product 健康仪表盘 | `scan_product_health` · 产品页“任务”标签的 `ProductHealth` | — |
| P3 | Issue 分组 | `issueGroup.ts` · `IssuesView` | 扩展 T-CU-0002 |
| P4 | Retro doc checklist | `retro-doc-checklist.md` · `RetroDocBanner` | — |
| P5 | Mermaid in task MD | `MarkdownWithMermaid` | — |
| P6 | `issue_tasks` 多对多 | `issue_tasks` 表 + `--tasks` + `issue-author` | 扩展 T-CU-0002 |
| P7 | `issue-author` skill | 独立 skill（不进 pipeline）| 扩展 T-CU-0002 |

`epic_task_id` 已废弃（只读兼容）。详见 ADR-022、ADR-023。

## 何时新增 task

- 由 prd-writer 在产出 PRD 五件套时铺；不在 bootstrap 期间手工添加
- 已存在的 task 的进度由 `popsicle context --product cli-ux` 汇总
- retro 增量（如 PROJ-42）可先记在 README Roadmap + 本表，正式 task 化走 prd-writer

## 健康度统计

> 由 living-doc-author 在重跑时刷新（living-docs · PROJ-97 · 2026-12-01）。

| 旅程阶段 | Task 数 | 平均行数 | 上次更新最久的 task | 未引用的 task |
|---|---|---|---|---|
| onboarding | 7 | 61 | T-CU-0001（约 175 天前）| 无 |
| daily-ops | 9 | 67 | T-CU-0002–0004（约 175 天前）| 无 |
| troubleshooting | 1 | 59 | T-CU-0005（约 175 天前）| 无 |
| admin | 1 | 59 | T-CU-0006（2026-12-01）| 无 |
| lifecycle | 3 | 54 | T-CU-0007（约 174 天前）| 无 |
