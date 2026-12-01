# Popsicle — Agent Instructions

This project uses Popsicle for spec-driven development orchestration.

> **Scope note (PROJ-17)**: this document describes the **self-host MVP command
> surface** actually implemented by `crates/cli-ux`. Legacy commands that are
> not listed here do not exist in the binary — see §Deferred & Removed Commands.

## Binary Resolution

When running `popsicle` commands, resolve the binary in this order:

1. `./popsicle` in the project root, if it exists
2. `./target/debug/popsicle` (the self-host build), if it exists
3. `popsicle` on the system PATH

```bash
# Linux / macOS
if [ -x "./popsicle" ]; then POPSICLE=./popsicle;
elif [ -x "./target/debug/popsicle" ]; then POPSICLE=./target/debug/popsicle;
else POPSICLE=popsicle; fi
```

Then use `$POPSICLE` in place of `popsicle` for all commands. If no binary is
found, build it first: `cargo build -p cli-ux`.

Run `popsicle doctor --format json` before starting work. It must report
`current_workspace_binary_match: true`; otherwise rebuild with
`cargo build -p cli-ux` and use `./target/debug/popsicle`.

## DevOps Entry Points (ADR-014)

- `make check` — fmt + clippy + test, all `-Dwarnings` (CI runs the same trio)
- `make golden` — full golden-baseline chain; `make intent` — Z3 intent validation
- `make install-hooks` — install the pre-commit hook (fmt/clippy/test)
- `scripts/install.sh [--prefix <dir>] [--uninstall]` — install the CLI (no UI, no completions — deferred)
- Releases: push a `v*` tag → `.github/workflows/release.yml` builds 4 targets

## Global Flags

Every command accepts:

- `--format json` — machine-readable output; errors also JSON with actionable `next`
- `--project <path>` — target a specific `.popsicle/` workspace (overrides default)
- `POPSICLE_PROJECT` env var — same as `--project`
- `POPSICLE_HOME` — override `~/.popsicle/` global config directory
- `--server <url>` — send the command to an HTTP API (`popsicle serve` or a team server) instead of the local state db; token from `POPSICLE_TOKEN`, else the local `daemon.json`

Workspace resolution: `--project` → `POPSICLE_PROJECT` → cwd walk (nearest `.popsicle/project.yaml`) → `global.json` default.
State lives outside the repository in `$POPSICLE_HOME/workspaces/<workspace_id>/` (ADR-034): `workspace_id` comes from
`.popsicle/project.yaml`, so every checkout and worktree of the repo shares one state directory. Without a
`workspace_id` commands fail and point at `popsicle init`.

## ⛔ MANDATORY: Before Starting ANY Development Task

You MUST follow this checklist before writing ANY code or making ANY changes.
No exceptions — not for "small" fixes, not for low-level modules, not for "just one line".

### Step 1: Check for an active pipeline run

```bash
popsicle issue list --format json
```

Issues with an active run show it via `popsicle issue show <key> --format json`
(`active_run_id` field). If your task matches an issue with an active run →
skip to **Step 4**.

### Step 2: If NO active run — find or create an Issue first

An Issue is REQUIRED before any pipeline run can start. `issue start` is the
ONLY way to create a pipeline run.

**2a.** Check `popsicle issue list --format json` for an existing matching issue.

**2b.** If none exists, create one. `--product` is required (maps to
`products/<name>/`; check recent issues for product ids in use). **Exception:**
`--pipeline migration-bootstrap` may omit `--product` (its `init` stage *creates*
the products), or pass the planned first-slice name as a placeholder.

**2b-i. MANDATORY — run `issue-author` before `issue create`**

Read `intent-coder/skills/issue-author/guide.md`（Issue 创建唯一入口，含 pipeline
决策树与门禁）。按 guide 填 `issue-create-report` 或同等检查项：

1. Search the product's requirements with `intent symbols products/<product>/intents`
   (every `.intent` file under it; one file per business domain) — does this capability
   already have a block?
2. Apply the pipeline decision tree (below) — **do not** default to
   `slice-delivery` for new UI/CLI features.
3. Set `--tasks` for **existing** tasks this run implements; use
   `--proposed-task "title|journey"` for **new** user journeys (then
   `slice-spec`, not `slice-delivery`).
4. Put **every** linked `task_id` in `--description` (CLI enforces this on
   `issue start` for `slice-delivery`).

```bash
popsicle issue create --type <product|technical|bug|idea> \
  --title "<concise title>" --product <product-id> --pipeline <name> \
  --tasks T-XXXX [--proposed-task "新旅程|daily-ops"] \
  --description "<what and why; must cite each --tasks id for slice-delivery>" \
  --format json
```

The bundled pipeline templates are:

| Pipeline | Use for | Default for `--type` |
|---|---|---|
| `migration-bootstrap` | first-time migration bootstrap | — |
| `migration-slice-spec` | migration slice spec chain | — |
| `migration-slice-delivery` | implement → equivalence → cutover → living-docs | — |
| `migration-preserve` | 保留 legacy 行为快车道：facts → @asis intent → intent-check → implement → equivalence → cutover → living-docs（跳过 debate/arch/rfc） | — |
| `product-greenfield-spec` | new product/module with no legacy code | `product` |
| `feature-spec` | incremental capability spec (no legacy facts) | — |
| `feature-arch-spec` | large incremental spec on existing product (PDR+ADR+task+intent) | — |
| `feature-delivery` | spec-ready feature implement + verify | — |
| `doc-retro-spec` | backfill PDR/task/intent after code merged | — |
| `doc-sync-weekly` | periodic tasks-index + PROJECT_CONTEXT §现在状态 | — |
| `arch-decision` | architecture decision (arch-debate → rfc → adr) | `technical`, `idea` |
| `fix-regression` | minimal fix loop (implement → verify) | `bug` |
| `platform-refactor` | internal refactor / infra | — |

Deprecated aliases (`slice-delivery`, `bugfix`, etc.) still resolve — see ADR-029.

If `--pipeline` is omitted, the issue type's default (last column) is used
(ADR-012 / ADR-029). Pass `--pipeline` explicitly when the default doesn't fit. Missing
templates self-heal: bundled definitions are installed on demand, and a
"pipeline not found" error lists all available templates.

**Pipeline routing（`issue-author` 内嵌，下表仅速查）：**

| Situation | Pipeline |
|---|---|
| New product module, no spec | `product-greenfield-spec` (`--type product` default) |
| Migration slice, capability not in intent yet | `migration-slice-spec` |
| Daily feature, capability not in intent yet | `feature-spec` |
| Large incremental on existing product (needs ADR) | `feature-arch-spec` |
| Spec decided, migration cutover | `migration-slice-delivery` |
| Spec decided, daily feature | `feature-delivery` |
| Architecture decision only | `arch-decision` (`--type technical` default) |
| Regression fix | `fix-regression` |
| Retro doc backfill | `doc-retro-spec` |

`migration-slice-delivery` / `feature-delivery` are **not** substitutes for spec work.

**CLI hard gate (`issue create`):** rejects `migration-slice-delivery` + `--proposed-task` together.
Rejects **`fix-regression` misuse** (`fix-regression-gate:*`) when `--type product` + `fix-regression`, or when
title/description indicates intent file edits, intent-coder skill-chain work, or new UI
capabilities (not single-point fixes). See `intent-coder/skills/issue-author/guide.md`.

**CLI hard gate (`issue start`):** `migration-slice-delivery` is rejected when the issue has
`proposed` task links, no `linked` tasks, `description` omits a linked `task_id`, or
linked tasks lack resolvable `related_intents` in `products/<product>/intents/`.

**intent-coder module (ADR-017):** compiled into the `popsicle` binary (`include_dir!`).
`popsicle init` extracts it to the state directory's `cache/modules/intent-coder/`. In the popsicle
monorepo, workspace-root `intent-coder/` overrides the embedded snapshot. Refresh:
`popsicle admin sync-intent-coder`. Legacy `popsicle module add` remains **deferred**.
`doctor --format json` reports `intent_coder_module` + `intent_coder_bundle`
(`embedded` | `workspace_root_override`). DMG ships only the CLI — module is inside the binary.

Show the created issue key to the user before proceeding.

### Step 3: Start the Issue (creates a pipeline run)

```bash
popsicle issue start <ISSUE-KEY> --format json
```

This creates the pipeline run, acquires the Spec lock, and returns `run_id`.
One active run per issue; complete or cancel before starting another.

### Step 4: Follow the pipeline

```bash
popsicle pipeline next --run <run_id> --format json
```

Execute the suggested action. NEVER skip pipeline steps or write code outside
of a pipeline run.

## Command Reference (complete)

This is the full implemented surface. Anything not listed here is deferred or
removed (see below).

### Setup & Diagnostics

- `popsicle init [--new-id]` — write `.popsicle/project.yaml` (with a new `workspace_id`) and create the state directory; `--new-id` gives a copied project its own `workspace_id`
- `popsicle doctor [--format json]` — binary/workspace provenance check
- `popsicle help` — top-level commands + full usage lines
- `popsicle ui [--project <path>]` — open the web UI: reuses or starts the local daemon (`popsicle serve`) and opens the browser with the token (ADR-038)

### Project（全局多项目，macOS DMG / `~/.local/bin` 安装）

- `popsicle project list` — 已注册项目 + 默认项
- `popsicle project add <path> [--name <n>]` — 注册已有 `.popsicle/` 工作区
- `popsicle project use <name|path>` — 设置默认项目
- `popsicle project remove <name> [--purge]` — 从注册表移除；`--purge` 同时删除该项目的工作目录
- `popsicle project current` — 当前解析到的工作区与来源

全局标志（任意命令）：`--project <path>`；环境变量 `POPSICLE_PROJECT`。注册表 `~/.popsicle/global.json`。

### Issue

- `popsicle issue create --type <t> --title "<t>" --spec <spec-id> [--pipeline <name>] [--priority <p>] [--description "<d>"] [--tasks T1,T2] [--proposed-task "title\|journey"] [--scope <glob,...>]` — `--scope` declares the paths the issue writes; `issue start` warns (or, with `workflow.scope_conflict: reject`, refuses) when tasks or scopes overlap another active run (`scope_warnings`)（`--epic-task` 已废弃）
- `popsicle issue list`
- `popsicle issue show <key>`
- `popsicle issue start <key> [--spec <spec-id>] [--pipeline <name>] [--worktree [--path <dir>]]` — `--worktree` creates a git worktree (default `../<repo>.wt/<KEY>`) on branch `idd/<KEY>` for the run; `.popsicle/project.yaml` must be committed
- `popsicle issue close <key> [--no-run "<reason>"]` — close after the run completes (fails while a run is active; with no completed run, `--no-run` must say why)
- `popsicle issue link <key> --tasks T1,T2 [--replace] [--drop-proposed]` — add/replace linked tasks after create (proposed→linked promotion)

### Pipeline

- `popsicle pipeline status --run <run_id>` — stage list with statuses
- `popsicle pipeline claim --run <run_id> --stage <stage>` / `pipeline release ...` — lease the current stage for your session (TTL `workflow.claim_ttl_minutes`, default 30, renewed by every command the session runs); while another session holds a live claim, `stage complete` fails with `claimed:`
- `popsicle pipeline next --run <run_id>` — what to do next
- `popsicle pipeline stage complete <stage> --run <run_id> [--confirm]` — complete a stage; `--confirm` required for stages with `requires_approval`. **Two independent axes gate completion**: (1) the **machine gate axis** — if the stage declares `gate:` in its pipeline yaml, the engine actually runs those checks (e.g. `cargo test` exit code, `baseline.yaml` number recompute, `realized_by` resolvable) BEFORE anything else and **`approval_mode: auto` cannot bypass them**; a failure returns `gate:<stage>:<name> — <evidence>`. (2) the **human approval axis** — `requires_approval` + `approval_mode`. Fix the gate condition, don't try to skip it.

### Product（ADR-036）

- `popsicle product pin <product> [--sha <commit>]` — set the product's pinned commit by hand. Stages marked
  `promotes: true` in the pipeline yaml (`living-docs`, `cutover`, `doc-sync`, `adr-close`, or a pipeline's last
  stage) pin it automatically when they complete. If your checkout does not contain the pinned commit, `pipeline next`
  reports `rebase_required` and the promoting stage cannot complete until you rebase; after the rebase the engine
  reruns the `spec` check before completing it.

### Progress（ADR-037）

- `popsicle context [--product <p>] [--format md|json]` — progress generated from the state db: active runs (stage,
  worktree, claim, last note), recently closed issues with the one-line conclusion of their last document, open items
  left in stage documents (`open_items`), the latest acceptance check. `pipeline next` attaches it on a run's first stage.
- `popsicle run note --run <run_id> <text>` — record where you are in the current stage; `pipeline next` and
  `pipeline claim` return the stage's latest 5 notes, so another session can pick up after a lease expires.

### HTTP API（ADR-040）

- `popsicle serve [--port <p>] [--open]` — local HTTP API v1 daemon: listens on `127.0.0.1` only, new random token per
  start in `$POPSICLE_HOME/daemon.json` (mode 0600); every request needs `Authorization: Bearer <token>` and a local
  `Host`/`Origin` (else 401/403). Requests run the same commands as the CLI, so responses are the CLI `--format json`
  objects. `Popsicle-Project` header selects the project, `Popsicle-Session` acts as a session; `/v1/ws?token=` pushes
  `{"type":"changed"}` on every state change. Endpoints: `crates/api-spec/openapi.yaml`; conformance suite:
  `cargo test -p api-spec` with `POPSICLE_API_URL` / `POPSICLE_API_TOKEN` against any implementation.

### Session（ADR-035）

- `popsicle session start [--label <name>]` — register this agent / terminal; then `export POPSICLE_SESSION=<id>`
- `popsicle session list` — open sessions with their live claims
- `popsicle session end [--session <id>]` — end a session and release its claims

Parallel work: one issue per worktree (`issue start <KEY> --worktree`), one session per agent; claim a stage before
working on it so other sessions see it in `pipeline next` (`claimed_by`, `lease_expires_at`).

### Document

- `popsicle doc create <skill> --title "<t>" --run <run_id>` — create a stage artifact under `artifacts/<run_id>/` in the state directory (the response's `file_path` is absolute); `<skill>` is an intent-coder skill name (see Skill Catalog)
- `popsicle doc list [--run <run_id>]`
- `popsicle doc show <doc_id>`
- `popsicle doc check <doc_id>` — validate frontmatter, filled body, placeholders (`[TBD`, `{{`), checkbox counts; exits 1 with `status: failed` until the document has real content. Run it after filling every stage document.

### Tool & Admin

- `popsicle tool run intent-validate [path=products] [format=<text|json>] [include_asis=true]` — `intent check <products/<p>/intents>` per product (needs intent >= 0.3; `--strict` for `intent.strict_products`)
- `popsicle tool run telemetry action=<guide|record|flush|status|report> run=<run_id> [span=…] [format=<text|json>]` — Agent 观测旁路（fail-open）；`action=guide` 打印 `intent-coder/tools/telemetry/guide.md`
- `popsicle tool run mermaid-diagram action=<guide|scaffold|validate> [type=…] [path=…] [title=…] [format=<text|json>]` — Mermaid 画图技能（PRD/task/RFC/ADR）；`action=guide` 打印 `intent-coder/tools/mermaid-diagram/guide.md`
- `popsicle admin checkpoint [--workspace <path>]` — merge the state db's WAL into `state.db` (run before copying the state directory to another machine)

Storage (ADR-013, ADR-033, ADR-034): the repository's `.popsicle/` holds only `project.yaml` (and optional
`pipelines/`). Everything else is in `$POPSICLE_HOME/workspaces/<workspace_id>/`: `state.db` (WAL; issues, runs,
stage progress, documents), `runs/<run>.evidence.json`, `artifacts/<run>/`, `cache/modules/intent-coder/`,
`roots.json`; telemetry spans are rows in `state.db` (`telemetry_events`). Every command is its own transaction, so parallel sessions never overwrite each
other or reuse an issue / doc number; run ids are ULIDs. `doctor` reports `workspace_id` and `state_path`.

### Named checks (gates)

Pipeline stages gate on named checks (`gate: - check: unit`). The project binds each name in
`.popsicle/project.yaml`; the engine runs the command at `stage complete` (every approval mode)
and records command, exit code, commit and evidence in `runs/<run>.evidence.json` in the state directory
(`pipeline status` shows them under `checks`):

```yaml
checks:
  spec:     {run: "popsicle tool run intent-validate path=products"}
  unit:     {run: "make test"}
  accept:   {run: "<acceptance command>", evidence: "{evidence_dir}/report.json",
             assert: {field: gate.verdict, op: "!=", value: fail}}
  contract: {skip: "<reason this project has no concept layer yet>"}
```

An unbound name fails the gate; `popsicle doctor` lists unbound names. Delivery pipelines may not
change `products/**/*.intent`, spec pipelines may not change `*.intent.bind.toml` (checked against
the run's base commit). A stage with a skill completes only when its document passes `doc check`
(including the skill's guards).

## Deferred & Removed Commands

**Deferred from the self-host MVP** (fail with a `deferred` error; do not use):
`module`, `skill`, `spec`, `namespace`, `prompt`, `git`, `memory`,
`registry`, `completions`.

**Removed permanently** (PDR-001): `checklist`, `item`, `sync`.

Replacement practices until these are re-adjudicated:

| Missing capability | Do this instead |
|---|---|
| `memory save/list` | record decisions as PDR/ADR files under `products/<product>/decisions/`, gotchas in `docs/PROJECT_CONTEXT.md` |
| `context search` | `popsicle context` for progress; `rg` over `products/`, `docs/`, and the state directory's `artifacts/` for content |
| `doc summarize` | write a `## Summary` section directly in the artifact document |
| `git link` | reference the run id and doc ids in the commit message body |
| `checklist check` | `popsicle doc check <doc_id>` validates content/checkboxes; check items off by editing `- [ ]` → `- [x]` in the document |
| `pipeline verify` | `pipeline status --run <run_id> --format json` must show every stage `completed` and `run_status: completed`; then `issue close <key>` |
| spec/namespace creation | specs are plain identifiers recorded on issues; reuse existing spec ids or introduce a new one in the issue and document it in `migration/traceability.md` |

## Workflow Rules

1. **NEVER write code without an active pipeline run** — no exceptions
2. **Issue → `issue start` → pipeline run** — `issue start` is the ONLY way to create pipeline runs and acquires an exclusive Spec lock
3. Always check `popsicle pipeline next --run <run_id>` before starting work on a step
4. Fill document sections with real content — template placeholders are rejected
5. **Stage completion** — follow `workflow.approval_mode` in `.popsicle/project.yaml` (also in the project-config marker below): `manual` (default) — STOP after each stage and wait for the user before `pipeline stage complete`; `auto` — after `doc check` passes you may complete stages without waiting (`--confirm` implied for `requires_approval`); `delegate-dangerous` — auto-complete non-dangerous `requires_approval` stages, but dangerous stages (`cutover`, `living-docs`) still need explicit human `--confirm`.
6. Stages marked `requires_approval` — apply the approval mode above; in `manual` mode the user MUST run `--confirm` themselves after review.
6b. **Machine gates run in every approval mode** — a stage's `gate:` predicates are evaluated by the engine at `stage complete` before the approval axis; `auto` does NOT skip them. If completion fails with `gate:…`, fix the underlying condition (make `cargo test` pass, fill real `legacy_pin`, make the golden numbers recompute, resolve `realized_by`) and rerun. `migration-slice-delivery` / `migration-preserve` ship gates on `cutover` and `equivalence`.
7. **Spec lock**: one active run per issue; do not operate on a spec locked by another run
8. Documents live under `artifacts/<run_id>/` in the state directory; decision records are promoted into `products/<product>/decisions/` at their stage's completion
9. **NEVER report a task as "complete" unless `pipeline status` shows all stages completed.** If stages remain, say which stages are remaining and what the next step is. Reporting completion prematurely is a critical error.
10. Run `popsicle tool run intent-validate path=products` before completing implementation/cutover stages when intents changed
11. Run `popsicle doc check <doc_id>` on every stage document after filling it; complete the run, then `popsicle issue close <key>` to close the loop
12. **Agent 观测（telemetry，fail-open）**：不确定用法时先 `popsicle tool run telemetry action=guide`；每个 pipeline stage 内至少上报一次 `gen_ai.chat`；编排 span 已自动写入，无需重复 `issue start` / `stage complete` 类事件；stage 末用 `action=report` 确认 `agent_coverage.gaps` 为空。

---

## Module: intent-coder

The following skills are provided by the `intent-coder` module. Use these
names with `popsicle doc create <skill>`.

### Skill Catalog

| Skill | Artifact | Inputs | States |
|-------|----------|--------|--------|
| `issue-author` | issue-create-report | none (standalone; **not** in pipeline yaml) | analyzing → drafting → completed |
| `adr-writer` | adr-finalization-report | rfc-writer, arch-debate | review → completed → reviewing → finalizing |
| `arch-debate` | arch-debate-record | prd-writer, fact-extractor, product-debate | debating → setup → completed → concluding |
| `cutover-author` | cutover-adr | equivalence-baseline, intent-consistency-check, shadow-implementer | drafting → completed → review → gating |
| `equivalence-baseline` | equivalence-report | shadow-implementer, fact-extractor | completed → inventory → running → reporting → review |
| `fact-extractor` | fact-extraction-report | none | completed → drafting → scanning → review |
| `intent-consistency-check` | intent-consistency-report | intent-spec-writer | review → completed → checking → reporting |
| `intent-spec-writer` | formal-acceptance-intent | prd-writer | completed → ingesting → tightening → verifying → review |
| `living-doc-author` | living-doc-sync-report | intent-consistency-check, prd-writer, shadow-implementer, equivalence-baseline, cutover-author | syncing → review → reporting → completed → scanning |
| `prd-writer` | prd-overview | product-debate, fact-extractor, project-init | scoring → ingesting → drafting → completed → review |
| `product-debate` | product-debate-record | fact-extractor, project-init | setup → debating → completed → concluding |
| `project-init` | project-init-plan | fact-extractor | planning → surveying → scaffolding → completed |
| `rfc-writer` | rfc | arch-debate, prd-writer, fact-extractor | review → completed → ingesting → scoring → drafting |
| `shadow-implementer` | implementation-coverage | adr-writer, rfc-writer, intent-consistency-check, fact-extractor | review → completed → verifying → implementing → scoping |
| `port` | port-coverage | intent-consistency-check, fact-extractor | scope → produce → review → completed |
| `golden-capture` | golden-capture-manifest / golden-capture-plan | fact-extractor | scope → capture → review → completed |
| `traceability-gen` | traceability-matrix | prd-writer, equivalence-baseline | scope → produce → review → completed |
| `verifier` | verification-report | equivalence-baseline, shadow-implementer | scope → verify → review → completed |
| `drift-detector` | drift-report | fact-extractor | scope → produce → review → completed |

> **迁移新增 skill（feedback S3/S5）**：`port`（verbatim 平移，对偶于 shadow-implementer 的重写）、
> `golden-capture`（rewrite 切片起 pinned legacy 录 fixture）、`traceability-gen`（从 task+baseline 机器派生覆盖矩阵）、
> `verifier`（独立验收，执行/验收分离，H6）、`drift-detector`（换 legacy pin 重跑 facts diff）。
> 统一生命周期见 `intent-coder/skills/LIFECYCLE.md`。
<!-- popsicle:project-config:start -->
## 本项目偏好

- **界面 / Agent 语言**：简体中文
- **产品文档目录**：`products/`
- **决策记录**：`products/<product>/decisions/{adr,pdr}/`
- **Pipeline 审批模式**：`delegate-dangerous`（危险操作需审批（其余代批））
- **Issue / 文档文案**：创建或更新 Issue / 文档时，`--title` 与 `--description` 使用简体中文（除非用户明确要求英文）。

### 阶段完成策略

非危险 `requires_approval` 阶段可由 agent 代批完成；危险阶段（`cutover`、`living-docs`）仍需用户显式 `--confirm`。
<!-- popsicle:project-config:end -->
