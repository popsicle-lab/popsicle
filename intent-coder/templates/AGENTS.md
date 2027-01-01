<!-- popsicle:agents:start -->
# Agent Instructions

This project uses [Popsicle](https://github.com/popsicle-lab/popsicle) for spec-driven development.
Popsicle maintains this block (`popsicle init`, project settings); write your own notes outside it.

## Before any change

1. `popsicle next` — what to do now, or whom to wait for; `popsicle issue list --format json` lists every issue.
2. No issue yet: choose the pipeline with `popsicle guide pipelines` (it names the guide to read first), then
   `popsicle issue create --type <t> --title "…" --product <p> --pipeline <name> [--tasks T-…] [--scope 'dir/**'] [--topic <topic>] [--after <KEY,…>] --format json`.
   **More than one issue for what was asked**: before starting any, decide how they belong together.
   - One pull request, the same files, or only worth accepting together → one topic: `popsicle topic create "…" --issues A,B`.
     Something comes up later: `popsicle topic add <topic> --issue <KEY>`, as long as the topic is open.
   - One needs the other's result → `popsicle issue depend <KEY> --on <KEY>`.
   - Neither → leave them apart. In a topic nobody is done until all pass.
3. `popsicle issue start <KEY> [--worktree]` — the only way to create a pipeline run. Issues of a topic share its one worktree:
   start them without `--worktree`.
4. Loop per stage: `popsicle pipeline next --run <id>` (the work order: goal, bounds, instructions, checks) → do the work → `popsicle doc create <skill> --title "…" --run <id>` →
   fill the document → `popsicle doc check <doc>` → `popsicle pipeline stage complete <stage> --run <id>`.
5. Finished only when `popsicle pipeline status --run <id>` shows every stage completed; then `popsicle issue close <KEY>`.

## Rules

- Never write code outside a run. Delivery pipelines must not edit `products/**/*.intent`; spec pipelines must not edit
  `*.intent.bind.toml`.
- Stage gates (`gate:` checks such as the unit tests) run on every `stage complete`, in every approval mode; fix the cause.
- `stage complete` also checks landed artifacts: an artifact whose skill declares `lands_at` (listed by `pipeline next`)
  must be written to a matching path in the repository by this run, not only to the stage document.
- Approval follows the project preference below (`manual` / `auto` / `delegate-dangerous`). It covers completing stages
  only, never answering for the user: an input, a pause-point reply or a confirmation the user did not give is written
  as simulated input (`【模拟输入】`) and listed for the user when the run ends; a dangerous stage's `--confirm` is the
  user's to add.
- A question only the user can answer: `popsicle decision ask "…" --issue <KEY> --option "…"`, then go on with `popsicle next`.
  Record an answer only when the user gave it (`--by`).
- Before saying a delivery is finished: `popsicle wrapup <KEY|topic>`. Closed issues are not a finished topic: `popsicle next` goes on with it.
  A step marked `outward` (push, pull request) only after the user agreed.
- When blocked (a gate fails, a command refuses, a write conflicts), report the cause and the fix to the user. Do not
  open another issue in its place, edit `.popsicle/project.yaml` to get past a check, or switch tools to get around it.
- Documents need real content: placeholders fail `doc check`; never invent `[TBD]` facts.
- Parallel work: `popsicle session start --label <name>`, `export POPSICLE_SESSION=<id>`, then
  `popsicle pipeline claim --run <id> --stage <stage>` before working; `popsicle run note --run <id> "…"` leaves progress
  for whoever continues; `popsicle pipeline release …` before asking a human to approve.
- Telemetry (fail-open): at least one `gen_ai.chat` per stage — `popsicle tool run telemetry action=guide`.

## Reference

- `popsicle guide commands` — every command and flag, removed commands and their replacements
- `popsicle guide pipelines` — pipelines, their stages, the default per issue type
- `popsicle guide skills` — skills, the document each produces, inputs and states
- `popsicle context` — project progress; `popsicle doctor --format json` — binary and workspace check
<!-- popsicle:agents:end -->
