---
artifact: rfc
rfc_id: RFC-0001
slug: collaboration-multisession
title: "协作与多会话：存储行级事务、工作目录、会话认领、API v1 与 Web UI"
target_product: cli-ux
status: Proposed
generated_by: rfc-writer
date: 2026-12-01
source_artifact: ".popsicle/artifacts/00000061-0000-4061-8006-61000000000061/doc-241.rfc-writer.md"
realized_by_adr: [ADR-033, ADR-034, ADR-035, ADR-036, ADR-037, ADR-038, ADR-039]
related_adrs: [ADR-033, ADR-034, ADR-035, ADR-036, ADR-037, ADR-038, ADR-039]
related_prd: "doc-239（prd-writer，PROJ-97）"
quality_score: 93
query_anchors:
  - "状态库为什么改行级事务？"
  - "workspace_id 怎么解析工作目录？"
  - "阶段认领租约怎么工作？"
  - "本地 API 怎么防 CSRF？"
---

# RFC: 协作与多会话（会话层 + HTTP API v1 + Web UI + 团队模式）

> 来源：合并设计文档 `POPSICLE_COLLABORATION_MULTISESSION.md`（D1–D21、C1–C9、
> §5 分阶段、§6 API、§7 数据模型、§8 I1–I11）+ arch-debate 纪要 doc-240。

## Context

popsicle 把整份状态库 `StateSnapshot` 在打开时读入内存、保存时 `DELETE` 全表再写回；无 WAL / busy_timeout，两个会话互相覆盖（§3.1）。`.popsicle/` 随仓库入库，每个 worktree 状态分叉（§3.3）。Tauri 桌面端有 47 个 IPC 命令（含写操作，§3.4）；仓库还有与非目标冲突的 agent-runtime（§3.5）。

## Goals

- 同一台机器多会话并行推进 Issue：号不撞、状态一致、阶段有认领、代码隔离在 worktree。
- 仓库 `.popsicle/` 只留配置；过程与协作状态放 `$POPSICLE_HOME/workspaces/<workspace_id>/`。
- 一套 OpenAPI v1 两种实现（个人版本地 daemon / 团队服务端）；`api-spec` crate 提供规格与黑盒一致性测试。
- Web UI 取代 Tauri；`popsicle ui` = 启动 daemon + 打开浏览器。
- 进度上下文（项目进度 + run 进度）由状态库生成。

## Non-Goals

- 不做向前兼容、不提供升级迁移命令、不从 git 重建（D21）。
- 不做多机个人版同步；不做 Agent 宿主 / Chat / 移动端（C3）。
- 不做离线排队再同步（D15）。
- 本 run 不改代码——交付 issue 见设计文档 §10。

## Quality Attributes (NFR)

| 属性 | 目标 | 守护手段 |
|---|---|---|
| 一致性 | N 进程并发 issue create 号不撞不丢（I8） | 多进程并发测试 |
| 安全 | 本地 API 拒绝缺令牌/非法 Origin/Host（I6） | 一致性测试 |
| 可用性 | `stage complete` 认本校验、无会话时无认领可完成（I4） | 单测 + golden |

## Proposed Design

### 分层

```mermaid
flowchart TD
  subgraph personal ["个人版（公开仓库 popsicle，MIT）"]
    cli["cli-ux（直连模式 / --server 客户端模式）"]
    serve["popsicle serve（127.0.0.1 + 令牌）"]
    ui["Web UI（Vite + React，HTTP + WS）"]
    db["SQLite 工作目录 ~/.popsicle/workspaces/<id>/"]
    cli --> db
    serve --> db
    ui --> serve
  end
  subgraph team ["团队版（私有仓库 popsicle-team）"]
    server["团队服务端（agent-server 骨架 axum + PostgreSQL）"]
    cli -- "--server <url>" --> server
  end
  apispec["api-spec crate：OpenAPI v1 + 黑盒一致性测试"]
  apispec -.-> serve
  apispec -.-> server
```

### 1. 存储行级事务（ADR-033，P1-1）

去掉 `StateSnapshot` 整份 load/save；每个操作一个事务，写操作 `BEGIN IMMEDIATE`；`journal_mode=WAL`、`busy_timeout=5000ms`；计数器（issue/run/doc 号）事务内原子自增。加多进程并发测试（I8）。

### 2. 工作目录与 workspace_id（ADR-034，P1-2/3/4）

- `.popsicle/project.yaml` 加 `workspace_id`；状态库、阶段状态、证据、观测数据、模块缓存移到 `$POPSICLE_HOME/workspaces/<workspace_id>/`（布局 §3.8）。
- 解析：从 cwd 向上找 `.popsicle/project.yaml` 读 `workspace_id`；找不到直接报错 `next: popsicle init`，无任何退回旧 `.popsicle/state.db` 的逻辑；不调用 git。
- 阶段状态进库：`stages` 表 + runs 新列（`worktree_path`/`branch`/`base_sha`/`head_sha`/`owner`/`status`）；`.popsicle/runs/*.json` 不再写，工作目录 `runs/<id>.evidence.json` 只留门禁证据。
- 新 run 号 ULID（D10）；历史号当不透明字符串。`telemetry_events` 表取代 `.popsicle/telemetry/`（D19）。
- `popsicle init --new-id`、`admin checkpoint`、`project remove --purge`；doctor 输出 `workspace_id`、`state_path`，`roots.json` 同 id 不同项目名告警。

### 3. 会话、阶段认领与 worktree（ADR-035，P1-5/6/7）

- `session start [--label]/list/end`；`POPSICLE_SESSION`；带会话命令自动续心跳（5 分钟）。
- `pipeline claim/release`；租约 TTL 默认 30 分钟（`project.yaml` 可配）；`pipeline next` 输出 `claimed_by`、`lease_expires_at`；`stage complete` 只在无有效认领或认领属于当前会话时成功；无会话调用在该阶段无有效认领时允许完成（I2–I4）。
- `issue start --worktree [--path]`：默认 `../<repo>.wt/<KEY>`、分支 `idd/<KEY>`；`issue close` 提示 `git worktree remove`；doctor 提示 `git worktree prune`。
- 表：`sessions`、`stage_claims`、`activity`。

### 4. 写入范围预检与晋升顺序（ADR-036，P1-8/9）

- `issue create --scope <glob,...>`（`issues.scope` JSON 数组）；`issue start` 检查与其他活跃 run 的 task 重叠与 scope 重叠，默认警告、`project.yaml` 可配置拒绝。
- `product_pins` 表；pipeline yaml stage 新增 `promotes: true`（引擎不硬编码阶段名）；bundled 标记 `living-docs`/`cutover`/`doc-sync`/`adr-close` 及无这些阶段的 pipeline 的最后阶段。
- 晋升类阶段完成时自动写 `pinned_sha = run.head_sha`（另留 `popsicle product pin`）；`base_sha` 落后且当前阶段 `promotes` → `pipeline next` 返回 `rebase_required`，rebase 并重跑 `intent-validate` 前不能完成（I5，D6/C6）。

### 5. 进度上下文（ADR-037，P1-11）

`popsicle context [--product] [--format md|json]` 从状态库生成（进行中 run / 最近关闭 issue 一句话结论 / open_items / 最近验收统计）；`pipeline next` 在 run 第一个阶段附带简报；`run note --run <id>` 进 `run_notes` 表，`pipeline next`/`claim` 返回该阶段最近 5 条（D14/C9/§5.6）。

### 6. HTTP API v1、本地 daemon 与 Web UI（ADR-038，P2/P3）

- `popsicle serve` 只监听 `127.0.0.1`、启动随机令牌、校验 `Origin`/`Host`（I6）；`popsicle ui` = 启动 daemon + 打开浏览器；CLI 保留直连模式 + `--server <url>`。
- 端点集 = §6 表 + §3.4 非 agent-runtime IPC 命令（文件对话框类由浏览器处理）；`GET /v1/capabilities` 决定页面；错误沿用 `status`/`message`/`next`。
- `ui/` 的 `invoke` 换 HTTP + WebSocket；删除 `crates/cli-ux/src/ui`、`ui` feature、Tauri 依赖与 DMG 桌面应用（Supersedes ADR-015）。

### 7. 团队模式（ADR-039，P4/P5）

- 编号权威：个人版 = 共享状态库，团队版 = 服务端（D11，`doc create` 预留决策编号、run 取消释放）。
- 团队版门禁以 CI 上报为硬证据，服务端只核对提交 SHA = `head_sha`（I11；astra-faber CI 先于服务端就位）。
- 影响范围声明 / 过期检测 / `context-recheck` 三步走（D13/D17，I10）；同一 product 最多一个打开的晋升 PR；服务端只读克隆每分钟 `git fetch --prune`；不可达直接报错（D15）。

### 数据模型（§7）

`stages`、`sessions`、`stage_claims`、`product_pins`、`activity`、`run_notes`、`telemetry_events`、`reservations`、`resource_claims`、`context_marks`；runs/issues 新列如上。个人版 SQLite，团队版 PostgreSQL，字段一致。

## Alternatives Considered

| 方案 | 否决理由 |
|---|---|
| 状态位置 A（git common dir 旁） | C7 已定 B；非 git 检出无 common dir |
| 文本快照入分支/从 git 重建（D12） | 不采纳：个人版单机、团队版服务端权威 |
| Tauri 可选外壳 | D18/C2：47 个写 IPC 双通道成本高，删除 |
| 单仓 `ee/` | 默认双仓库（§9-7）|
| agent-server 公开扩展 | C1：闭源服务端破坏 MIT 边界 |

## Intent & Decision Mapping

| 核心技术声明 | 目标 intent 层 | 决策载体 | intent block | 备注 |
|---|---|---|---|---|
| 行级事务、计数器原子自增 | `collaboration.intent` | ADR-033 | `CollabI8ConcurrentIssueCreateDistinct` | I8 |
| 同 workspace_id 解析同一工作目录 | `collaboration.intent` | ADR-034 | `CollabI9WorkspaceStateOutsideRepo` | I9 |
| 认领唯一 / 过期等同无 / 完成认本 | `collaboration.intent` | ADR-035 | `CollabI2`/`CollabI3`/`CollabI4` | I2–I4；I1 现有 |
| 落后 base 拦截晋升 | `collaboration.intent` | ADR-036 | `CollabI5StaleBaseBlocksPromotion` | I5 |
| 本地 API 令牌 + Origin/Host | `collaboration.intent` | ADR-038 | `CollabI6LocalApiRejectsBadAuth` | I6 |
| delivery 不改 intent 文件 | `collaboration.intent` | ADR-038 | `CollabI7DeliveryKeepsIntents` | I7 现有 |
| 未核对过期标记拦截晋升 | `collaboration.intent` | ADR-039 | `CollabI10UnackedContextMarkBlocksPromotion` | I10 |
| CI 证据 SHA = head_sha | `collaboration.intent` | ADR-039 | `CollabI11CiEvidenceMatchesHeadSha` | I11 |

## Risks & Mitigations

| 风险 | 触发条件 | 缓解 |
|---|---|---|
| 状态外移破坏 dogfood | astra-faber 升级 | 维护者手工迁移一次；无兼容路径 |
| 47 个 IPC 删除丢功能 | P3 | 端点集逐项对账，agent-runtime 相关除外 |
| lease 过期误释放 | 会话掉线 | 心跳 5min + TTL 30min，可配 |
| 团队证据造假 | 恶意 CI | I11 SHA 核对 |

## Migration / Rollout

无兼容路径：astra-faber 由维护者在 P1 交付后一次性手工迁移（§11）；其余项目在下一个 `popsicle init` 自然采用新布局。

## File Manifest

### ARCHITECTURE.md 顶层增量
- [x] `products/cli-ux/ARCHITECTURE.md` § File Manifest — 新增工作目录/会话/认领/API 相关行；§ Open Decisions 更新

### Intent 文件
- [x] `products/cli-ux/intents/collaboration.intent` 追加 block：`CollabI1..CollabI11`（种子 `collaboration-seed.intent`，intent-spec 阶段收紧）

### 决策记录
- [x] `products/cli-ux/decisions/adr/ADR-033..039-*.md`（adr 阶段落盘，Status: Accepted）

### 交付 issue（informational）
- 存储行级事务 / 工作目录+ULID / 会话认领 worktree / 写入范围与晋升 / 进度上下文 / HTTP API+daemon / Web UI 删 Tauri / 团队服务端 / 上下文层三步 / 去 agent-runtime（platform-refactor）

## Ingest Checklist

- [x] arch-debate 纪要 doc-240 已读
- [x] PDR-008、doc-239、设计文档 §3/§5/§6/§7/§8 对齐
- [x] RFC-0001（cli-ux proposals 无既有 RFC）

## Quality Checklist

- [x] Context / Goals / Non-Goals / NFR / Proposed Design / Alternatives / Intent Mapping / Risks / Rollout / File Manifest 齐全
- [x] 模块图 + 分层图各 ≥1（mermaid）
- [x] Intent Mapping 每行有决策载体与 block
- [x] NFR 不进 contracts（D2）
- [x] File Manifest 与 ADR Consequences 镜像

## Review Checklist

- [x] 现在时书写，无「将会」
- [x] 不改 .rs/.ts/yaml；`promotes` 字段仅写入 ADR-036
- [x] realized_by_adr 与 ADR-033..039 双向回链
