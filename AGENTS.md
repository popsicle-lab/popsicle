<!-- popsicle:agents:start -->
# Agent Instructions

This project uses [Popsicle](https://github.com/popsicle-lab/popsicle) for spec-driven development.
Popsicle maintains this block (`popsicle init`, project settings); write your own notes outside it.

## Before any change

1. `popsicle issue list --format json` — find the issue; one with an `active_run_id` already has a run.
2. No issue yet: choose the pipeline with `intent-coder/skills/issue-author/guide.md` (`popsicle guide pipelines` lists
   them), then `popsicle issue create --type <t> --title "…" --product <p> --pipeline <name> [--tasks T-…] [--scope 'dir/**'] --format json`.
3. `popsicle issue start <KEY> [--worktree]` — the only way to create a pipeline run.
4. Loop per stage: `popsicle pipeline next --run <id>` → do the work → `popsicle doc create <skill> --title "…" --run <id>` →
   fill the document → `popsicle doc check <doc>` → `popsicle pipeline stage complete <stage> --run <id>`.
5. Finished only when `popsicle pipeline status --run <id>` shows every stage completed; then `popsicle issue close <KEY>`.

## Rules

- Never write code outside a run. Delivery pipelines must not edit `products/**/*.intent`; spec pipelines must not edit
  `*.intent.bind.toml`.
- Stage gates (`gate:` checks such as the unit tests) run on every `stage complete`, in every approval mode; fix the cause.
- Approval follows the project preference below (`manual` / `auto` / `delegate-dangerous`).
- Documents need real content: placeholders fail `doc check`; never invent `[TBD]` facts.
- Parallel work: `popsicle session start --label <name>`, `export POPSICLE_SESSION=<id>`, then
  `popsicle pipeline claim --run <id> --stage <stage>` before working; `popsicle run note --run <id> "…"` leaves progress
  for whoever continues; `popsicle pipeline release …` before asking a human to approve.
- Telemetry (fail-open): at least one `gen_ai.chat` per stage and `popsicle.run.score` after `doc check` passes —
  `popsicle tool run telemetry action=guide`.

## Reference

- `popsicle guide commands` — every command and flag, removed commands and their replacements
- `popsicle guide pipelines` — pipelines, their stages, the default per issue type
- `popsicle guide skills` — skills, the document each produces, inputs and states
- `popsicle context` — project progress; `popsicle doctor --format json` — binary and workspace check
<!-- popsicle:agents:end -->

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

## Developing popsicle itself

- Use the binary built from this checkout: `cargo build -p cli-ux`, then `./target/debug/popsicle`
  (`doctor` must report `current_workspace_binary_match: true`). The repo's `intent-coder/` overrides the embedded copy.
- Checks: `make check` (fmt + clippy + test, `-Dwarnings`, same as CI) · `make golden` (golden scripts in
  `tests/golden/`) · `make intent` (Z3 over `products/`) · `make build-ui` (web UI embedded into the binary).
- Where things live and the rules for decision records: [`CONTRIBUTING.md`](CONTRIBUTING.md).
- Talk to the user in Chinese; keep code, commit messages and identifiers in English.
- Rust is pinned in `rust-toolchain.toml` (CI, Release and local builds use the same version); bump it there on purpose and fix the new clippy lints in the same change.
