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
