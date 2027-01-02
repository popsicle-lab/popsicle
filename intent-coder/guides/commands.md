# popsicle command reference

> Printed by `popsicle guide commands`. Workflow rules live in `AGENTS.md`; pipelines and skills: `popsicle guide pipelines|skills`; how to do one skill's work: `popsicle guide skills/<name>`.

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

## Commands

### Setup & Diagnostics

- `popsicle init [--new-id]` — write `.popsicle/project.yaml` (with a new `workspace_id`) and create the state directory; `--new-id` gives a copied project its own `workspace_id`
- `popsicle doctor [--format json]` — binary/workspace provenance check
- `popsicle help` — top-level commands + full usage lines
- `popsicle ui [--project <path>]` — open the web UI: reuses or starts the local daemon (`popsicle serve`) and opens the browser with the token (ADR-038)

### Project（全局多项目）

- `popsicle project list` — 已注册项目 + 默认项
- `popsicle project add <path> [--name <n>]` — 注册已有 `.popsicle/` 工作区
- `popsicle project use <name|path>` — 设置默认项目
- `popsicle project remove <name> [--purge]` — 从注册表移除；`--purge` 同时删除该项目的工作目录
- `popsicle project current` — 当前解析到的工作区与来源

全局标志（任意命令）：`--project <path>`；环境变量 `POPSICLE_PROJECT`。注册表 `~/.popsicle/global.json`。

### Machine（ADR-044）

One registry of machines in `$POPSICLE_HOME/machines.db`, shared by every project. A machine has a fixed `id` and a display
name; it is recognized by the system's own identifier, so registering it again, renaming it or restarting it never adds a
second one. A project is identified by its `workspace_id` and may use a machine only after `link`.

- `popsicle machine register [--name <n>]` — register this machine, or refresh its record (keeps id, links and state)
- `popsicle machine list [--local|--cached]` / `popsicle machine show [--machine <id|name>]` — resources (unreadable values are `null`), when they were
  observed, management state, linked projects, and `can_accept` for the current project with every reason in `refusals`:
  `paused`, `retired`, `offline` (not heard from for 2 minutes), `not_linked`
- `popsicle machine link|unlink [--machine <id|name>]` — allow / withdraw the current project's use
- `popsicle machine rename <new-name> [--machine <id|name>]`
- `popsicle machine pause [--reason <r>]` / `resume` / `retire [--reason <r>]` — stop taking new work for now, take it again, mark
  as no longer used; none of them stops work already running. Background checks wait; checks that `stage complete` runs itself
  are not held back

- `popsicle machine configure [--slots <n>] [--role <a,b>] [--tool <a,b>]` — how much it runs at once and what it offers
  (`none` clears a list). One slot until configured; popsicle does not guess from the number of CPUs
- `popsicle machine executor add <name> [--kind local|github-actions]` / `executor remove <name>` — channels that receive work.
  popsicle hands work only to `local` ones (every machine has one); a GitHub runner is GitHub's to schedule, idle or not
- `popsicle machine pool add|remove <pool>` — group machines for a check to choose from. Pools have no slots of their own
- `popsicle machine fit <check>` — for every machine, whether it can take the current project's check now and all reasons why
  not; `waiting_helps` is false when something has to be changed first

A check states its needs in `checks.<name>.resources` (all optional):

```yaml
checks:
  accept: {run: "…", resources: {slots: 3, tools: [docker], exclusive: [cargo-target], os: linux, arch: x86_64, role: build, pool: ci}}
```

`slots` is its cost (default 1); `exclusive` names things only one task on a machine may use at a time. All projects, pools and
executors of a machine draw on its one number of slots.

#### Machines over SSH (PDR-037)

See a development machine that is only reachable by SSH beside this one. It is a view: no work is sent there, and nothing seen there
counts here. Both ends need a popsicle with `machine snapshot`; 0.15.0 and older cannot be looked at and have to be upgraded there.

- `popsicle machine add --ssh <alias>` — once, with a `Host` of your SSH configuration for which `ssh <alias>` logs in without a question.
  The machine has to be registered there (`popsicle machine register` on it). One machine is listed once, whatever alias leads to it
- `popsicle machine remove --ssh <alias>` — stop looking; nothing changes there
- `popsicle machine confirm --ssh <alias> --identity <id>` — the alias leads to another machine now, and that is right; the command to
  copy, with the identity, is in `machine list`
- `machine list` and `queue list` ask every such machine, side by side and for at most 8 seconds (`POPSICLE_SSH_TIMEOUT`, 1 to 60);
  `--cached` shows what was seen last, `--local` only this machine. In JSON they are apart, in `ssh_machines`: `machines` and `jobs`
  stay this machine's. `current: false` means out of date: `seen_at` says since when, `problem` why, with its `next`
- A job there is named `<alias>/<job>`; `queue cancel|retry|log|wait|show` refuse it and say what to run there. A machine out of sight
  says nothing about its jobs: do not take them for failed or finished
- No jobs does not mean idle: GitHub runners, locks taken by hand and other load are not seen. The disk is the volume of popsicle's own
  files, not the one projects work on. Jobs of projects
  that have no state here are only counted, for each machine (`open_jobs.other_projects`); so are those of a project removed here while
  the machine is out of sight. What has state here decides what is listed; it is not a permission, and neither is `machine link`

ssh runs in batch mode with strict host key checking, whatever your configuration says: it asks nothing, accepts no key and forwards
nothing. What is known is kept in `$POPSICLE_HOME/ssh-machines.db`, for you only; it is not shared in team mode.

Without `--machine` the command acts on this machine. Records stay on the machine they describe; team mode does not share them.

### Pack（PDR-021）

A pack is a directory with `module.yaml`, `pipelines/` and `skills/`. Packs are installed once per `$POPSICLE_HOME`, every version is kept, and
none goes into the repository or into your agent. A run is locked to the content it was started with (name, version, digest and pipeline):
installing, choosing or updating a pack only affects new runs. If that content is gone or was changed, the run's commands fail and say how to
restore it; popsicle never falls back to another version.

- `popsicle pack list` — installed versions, which one new runs of this project get, and who uses each
- `popsicle pack install <directory|git-url> [--ref <r>]` — `--built-in` restores the pack that comes with popsicle
- `popsicle pack use <pack>[@<version|digest>] [--issue <KEY> | --topic <topic>]` — for new runs of the project, of one issue, or of a topic's issues; `--built-in` goes back
- `popsicle pack update <pack>` — install what its source has now; choose it with `pack use`
- `popsicle pack remove <pack>@<version|digest>` — refused while a run under way or a choice needs it

```yaml
# module.yaml
name: my-process
version: "1.2.0"
requires: {popsicle: "0.12.2", intent: "0.5.0"}     # optional: lowest versions
default_pipelines: {technical: quick-change}         # optional: per issue type
start_with: choose-pipeline                          # optional: skill to read before choosing a pipeline
```

In team mode the choice, the locks and the content are shared with the team. A repository with its own `intent-coder/module.yaml` always uses that.

### Queue（PDR-020）

A check with `background: true` runs from the local queue instead of inside `stage complete`: on the commit, in a checkout of
its own, in a process that needs neither your terminal nor the scheduler. `stage complete` submits it and answers `pending`
with the job id; run it again when the job is finished (or use `--wait`). Commit first: a dirty worktree is refused, and you can
go on editing while the check runs. Submitting the same check for the same commit is the same job; a newer commit cancels older
jobs of the run that have not started, and a result only counts for its own commit.

```yaml
checks:
  accept:
    run: "<acceptance command>"
    background: true
    resources: {slots: 3, disk_gb: 40, exclusive: [cargo-target]}   # see Machine
    timeout_minutes: 90
    retries: 1                      # after environment failures and interruptions; default 1
    preflight: "docker info"        # has to succeed first; else the machine is at fault, not the code
```

- `popsicle queue list [--limit <n>] [--local|--cached]` — queued and running jobs of all projects with what they wait for, and the latest finished ones; `more` is how many finished ones it leaves out
- `popsicle queue show <job>` — its attempts: machine, seconds queued and run, outcome, path of the log
- `popsicle queue log <job> [--attempt <n>] [--bytes <n>]` — the end of what an attempt wrote (the last one, 64 KiB unless asked); `cut` says that there is more before it
- `popsicle queue wait <job> [--timeout <seconds>]` — exits 0 only when it passed
- `popsicle queue cancel <job>` / `popsicle queue retry <job>`

Outcomes: `passed`, `failed` (the check says no), `environment` (exit code 75, preflight or checkout failed), `interrupted`,
`canceled`, `timed_out`. First come, first served; a job that fits beside the running ones may start before one that does not,
but not after that one has waited 10 minutes. The machine has to be registered and linked (`popsicle machine`).

Checkouts are git worktrees under `$POPSICLE_HOME/checkouts/`; ignored files (build caches) stay between runs, untracked ones do
not. Ignored files your check needs, such as `.env`, are not there. Checks without `background` still run inside
`stage complete` and take no slots, so keep other locks you rely on. GitHub workflows are neither started nor scheduled.

### Cache（PDR-029）

- `popsicle cache` — what is stored on this machine: answers kept from the team host, packs, checkouts of the queue, workspaces nothing was ever
  recorded in, the records themselves, and the worktrees of every project. Each with its size and whether, or why not, it can be removed
- `popsicle cache clean [--dry-run]` — removes what can be made again and nobody uses. State, documents and evidence are never removed; for a
  worktree popsicle made and no run writes in, the command to remove it is given instead

### Decisions, events and the wrap-up（PDR-026）

- `popsicle decision ask <question> [--issue A,B | --topic <topic>] [--option <text>]... [--context <text>] [--not-blocking] [--supersedes <id>]` —
  record a question for a person. Until it is decided, the issues it is about cannot start or complete a stage, and `next` lists them as waiting;
  go on with something else. `--not-blocking` only records it
- `popsicle decision list` · `decision show <id>` · `decision answer <id> --option <n> | --other <text> --by <who> [--reason <text>]` — `--by` is
  whoever decided. **Never answer for the user.** An answer from the session that asked is marked `self_answered` and shown in `wrapup`. What is
  decided stays; ask again with `--supersedes`
- `popsicle decision shelve <id> --reason <text> --until <text> | --until-issue <KEY>` · `decision resume <id>` — put it off. It still holds its
  issues up; once `<KEY>` is closed it is `due`
- `popsicle events [--since <n>] [--wait <seconds>] [--mainline]` — what became true since event `<n>`: `ready`, `decision_needed`, `decided`,
  `decision_due`, `check_finished`, `mainline_broken` (only with `--mainline`). Each fact comes once; `last` is the number to read on from. Numbers
  belong to this machine. popsicle starts and tells nobody
- `popsicle wrapup <KEY|topic>` — is it really finished: stages, uncommitted and unpushed changes, for a topic whether its last commit was verified,
  the pull request as GitHub has it, permission to merge, open questions, and with `workflow.independent_review: true` an approval of the last commit
  by a person who wrote none of it. What is asked depends on `workflow.delivery`. Each answer is `good`, `bad` or `unknown`; only all `good` is
  finished (else exit 1). `step` says where the delivery is and what comes next, as `next` does; asking here refreshes what `next` knows of GitHub.
  It changes nothing outside this machine

### Metrics and problem reports（PDR-027）

- `popsicle metrics [--days <n>] [--product <p>]` — from what runs recorded: checks executed and their time, time in a queue where it is known,
  results reused, the share that passed the first time, failures that then passed (another commit: rework; the same one: unstable), executions of
  what had passed on the same commit, machine time per issue (joint acceptance is split among the members), work that is merged while its issue is
  open, and later bugs about delivered tasks. Every share comes with its count and total; without data there is none
- `popsicle metrics packs` — completed runs of the same pipeline and issue type by what their pack contained (PDR-035): two contents under one
  version are two groups, told apart by their digest. A difference needs 5 runs on each side and is given only between fixed contents. Runs with the
  repository's own `intent-coder/` (`live`) and runs from before there were locks (`unrecorded`) are listed on their own and compared with nothing.
  It says nothing about which one is better: the work was different. In JSON, `versions[].pack` is `name@version` or `null` and may occur twice;
  which content it was is `versions[].content` (`source`, `digest`), and for a change `from_digest` and `to_digest`
- `popsicle problem <run_id> --check <check> --out <dir>` — the last result of a check as material for the maintainers of a tool: versions,
  configuration, exit code, the end of the log. Secrets, paths, names and addresses are replaced; when something still looks private nothing is
  written. **It is sent nowhere**; read it before you pass it on

### Mainline and external evidence（PDR-025）

- `popsicle mainline` — asks GitHub (through `gh`) for each check on the default branch: the last known state and, when it fails, the last good
  commit, the first bad one and what was merged between. A merge is blamed only when it is the only one. Then the open pull requests in the order
  to merge them, each with what stands in its way. popsicle merges nothing and updates no branch
- `popsicle check run <check> --out <dir> [--product <p>] [--base <commit>]` — for a workflow: runs the project's check in this checkout and
  writes the result, its reports and a digest of every file to `<dir>` (outside the checkout). Needs the repository and no workspace
- `popsicle check delegate <check> --run <run_id> | --topic <topic>` — start the workflow for the pushed commit you are at. Needs
  `dispatch: true`; refused while one is under way. `stage complete` never starts one
- `popsicle check results <check> --run <run_id> | --topic <topic>` — the workflow's runs for this commit, which one counts, and why others do not

No external result counts unless the project names the workflow for that check:

```yaml
checks:
  accept:
    run: "<acceptance command>"
    external:
      workflow: .github/workflows/delegate.yml
      artifact: "popsicle-{check}-{product}"   # default
      dispatch: true                            # `check delegate` may start it
      required: true                            # never run it here; without a result the stage waits (`pending`)
```

The workflow takes the inputs `check`, `product` and `base_sha`, has `run-name: popsicle ${{ inputs.check }} ${{ inputs.product }}`, calls
`popsicle check run` and uploads the directory. A result counts when all of this holds, and `check results` names what does not:

- the run belongs to this repository and this workflow, ran on `workflow_dispatch` or `push`, and succeeded. On `pull_request` GitHub checks out a
  merge commit instead of yours;
- the workflow file is the same on your commit and on the default branch;
- what it checked out is your commit, without changes; check configuration, product and base are the same;
- every file it lists is there and unaltered.

It is then judged like a local result (red, green, coverage), and the record has `external` with the run and how long it queued, ran and took to
fetch. Naming a workflow says that its result is as good as one from here; put what it depends on in `environment` to see it in the record.
GitHub manages its runners; they take no slots of your machines.

### Issue

- `popsicle issue create --type <t> --title "<t>" --product <p> [--pipeline <name>] [--priority <p>] [--description "<d>"] [--tasks T1,T2] [--proposed-task "title\|journey"] [--scope <glob,...>] [--topic <topic>] [--after <KEY,...>]` — `--topic` puts it into an open topic and `--after` lets it wait for others; when either is refused the issue is not created. `overlaps` lists open issues that write in the same place and are not related to it, `relate` how to relate them: advice, nothing is done by itself. `--scope` declares the paths the issue writes; `issue start` warns (or, with `workflow.scope_conflict: reject`, refuses) when tasks or scopes overlap another active run (`scope_warnings`)（`--epic-task` 已废弃）
- `popsicle issue list` — `issues` is an array of objects; one with an `active_run_id` has a run under way, one with a `topic` belongs to that open topic
- `popsicle issue show <key>` — with `tasks` and `runs` (and the pack each run is locked to) as arrays, its open `topic`, and what it `depends_on`
- `popsicle issue edit <key> [--title <t>] [--description <d>] [--priority <p>] [--scope <glob,...>]` — correct what was written; number, linked tasks and runs stay. The description need not repeat task ids
- `popsicle issue start <key> [--spec <spec-id>] [--pipeline <name>] [--worktree [--path <dir>]]` — `--worktree` creates a git worktree (default `../<repo>.wt/<KEY>`) on branch `idd/<KEY>` for the run; `.popsicle/project.yaml` must be committed
- `popsicle issue close <key> [--no-run "<reason>"]` — close after the run completes (fails while a run is active; with no completed run, `--no-run` must say why)
- `popsicle issue link <key> --tasks T1,T2 [--replace] [--drop-proposed]` — add/replace linked tasks after create (proposed→linked promotion)

### Topic, dependencies and next（PDR-023）

A topic delivers several issues from one worktree, branch (`topic/<id>`) and pull request, with one acceptance. A single issue needs no topic.
Topics and the order of issues are in the state db, a team's on its host (PDR-030).

- `popsicle next [--topic <topic>] [--product <p>]` — answers at once: `do` (an issue or topic, why, and the command), `wait` (for whom and why),
  or `none` (no issue and no topic is open). A run whose directory is on another machine is in `wait`. Work under way comes first, then a topic that can be verified, then new issues by priority and age.
  A topic whose issues are all done goes on here until it is closed (PDR-032): not committed, to be verified (again), to be pushed, without a pull request, waiting for checks, a review or
  the merge, to be closed. `next` does not ask GitHub; it uses what `wrapup` or `topic show` heard last, says when that was, and forgets it once the branch moves. A step with
  `"outward": true` (push, pull request) changes something outside this machine: **do it only when the user agreed**; the response's own `next` is then `popsicle wrapup <topic>`
- `popsicle issue depend <KEY> --on A,B [--remove]` — `<KEY>` cannot start before A and B are closed, or, in the same topic, ready for joint
  acceptance. A circle is refused. Priority never overrides a dependency
- `popsicle topic create <title> [--issues A,B] [--description <d>]` · `topic list` · `topic show <topic>` (members, directory, branch, last
  joint acceptance, and the pull request as `gh` reports it, `unknown` when it cannot be asked)
- `popsicle topic add <topic> --issue <KEY> [--alone]` · `topic remove <topic> --issue <KEY>` — at any time until the topic is closed, also when
  its members are under way or verified: it then waits for the new one and is verified again. An issue joins before it starts and is in one open
  topic at most. `--alone`: verified on its own first as well
- `popsicle topic verify <topic> [--wait]` — once every member is ready and the directory is clean: runs the joint checks once per product on
  the current commit. When every clause holds, all waiting members complete their stage with this evidence; otherwise none does, and each failed
  clause sends the issue it belongs to back (`returned`), or is listed as `unattributed`. A new commit needs a new acceptance
  (in another environment or with another configuration, too). `topic list` and `topic show` give `last_verification.applies`, whether the last result is about what is
  there now, and `delivery`: `phase`, `why`, `command`, `outward`, `waits` (somebody else's turn)
- What counts as delivered is `workflow.delivery` in `.popsicle/project.yaml`: `pull-request` (pushed and merged), `push` (on a remote), `local` (committed).
  Without it: `local` when there is no remote repository, else `pull-request`. A project that does not use pull requests says `push`
- `popsicle topic close <topic>` — after all issues are closed (and the pull request merged, with `workflow.close_after_merge: true`)
- `popsicle worktree list` · `popsicle worktree take --run <run_id>` — who writes in the worktrees popsicle made, and taking one over

Members start with `issue start <KEY>`, not with `--worktree`: a topic has one worktree. The first one creates it, and when it was removed the
next one gets it back on the same branch. One issue at a time writes there: another one is refused and told who
does. The directory is free again when the run ends or waits for joint acceptance. After `worktree take`, the former run cannot complete stages
there. Checkouts you made yourself are not
guarded, only pointed out in `scope_warnings`.

A member's `stage complete` runs its other checks as usual and then stops at the joint one (`pending`). Joint checks are `accept` by default;
set `joint: true|false` on a check to change that. Changes to paths in `workflow.verify_alone` (globs; protocols, schemas, security decisions)
are verified on their own first. After the joint acceptance, one document per skill serves the whole topic.

### Pipeline

- `popsicle pipeline status --run <run_id>` — stage list with statuses
- `popsicle pipeline claim --run <run_id> --stage <stage>` / `pipeline release ...` — lease the current stage for your session (TTL `workflow.claim_ttl_minutes`, default 30, renewed by every command the session runs); while another session holds a live claim, `stage complete` fails with `claimed:`
- `popsicle pipeline next --run <run_id>` — the work order of the current stage: `goal` (issue, tasks), `bounds` (paths you may and may not change),
  documents of earlier stages, `gates`, `deliver` (how to hand in), and per skill the `instructions` themselves, with templates and the `lands_at`
  paths of artifacts that must land in the repository. It needs no skill files in your environment. `pack` says which version they come from
- `popsicle pipeline read --run <run_id> [--skill <s>] [--doc <file>] [--section <title>]` — the rest of long instructions (when
  `instructions_complete` is false, by a title from `sections`), or one of the files in `readable`: templates, references, the method
- `popsicle pipeline stage complete <stage> --run <run_id> [--confirm] [--no-reuse] [--wait]` — complete a stage; `--wait` stays until its background checks are finished; `--no-reuse` runs every check even where an earlier result could be reused (see Named checks); `--confirm` required for stages with `requires_approval`. **Two independent axes gate completion**: (1) the **machine gate axis** — if the stage declares `gate:` in its pipeline yaml, the engine actually runs those checks (e.g. `cargo test` exit code, `baseline.yaml` number recompute, `realized_by` resolvable) BEFORE anything else and **`approval_mode: auto` cannot bypass them**; a failure returns `gate:<stage>:<name> — <evidence>`. (2) the **human approval axis** — `requires_approval` + `approval_mode`. Fix the gate condition, don't try to skip it. Before the gates, the engine checks that each stage document passes `doc check` (`doc-required:` / `doc-check:`), that every artifact whose skill declares `lands_at` has a matching file in the repository added or changed by this run (`landing:<stage>:<skill>/<artifact>:<patterns>`; without a git base a matching file is enough), and the run's boundary (`boundary:`).

### Product（ADR-036）

- `popsicle product pin <product> [--sha <commit>]` — set the product's pinned commit by hand. Stages marked
  `promotes: true` in the pipeline yaml (`living-docs`, `cutover`, `doc-sync`, `adr-close`, or a pipeline's last
  stage) pin it automatically when they complete. If your checkout does not contain the pinned commit, `pipeline next`
  reports `rebase_required` and the promoting stage cannot complete until you rebase; after the rebase the engine
  reruns the `spec` check before completing it.

- `popsicle product map [<product>]` — what the product promises and what of it is verified (PDR-024): capability → promise → rule → clause, from
  `intent symbols` and the acceptance records. A clause is `holds`, `held_before`, `violated`, `unproven` (not exercised, left to a person, …) or
  `no_evidence`. What was found (`state`) and whether it is about what is there now (`current`) are two things (PDR-032): evidence applies on the
  conditions a check result is reused on (same commit, clean then and now, same configuration, environment and report), and a pass that does not
  apply is `held_before`, not `holds`; `evidence[].acceptance.reasons` says why. Rules no promise names are `unclassified`. Capabilities come in the
  order the `product` declares them. `rules[].implementation` is what the acceptance bindings call for a rule, `null` when none has it. What the installed
  intent-lang cannot print (product name and summary, lifecycles) is listed in `missing`. Without a product: a summary of each one
- `popsicle product traces <product>` — bounded searches and replays that checks reported (PDR-026): scope, limits, shortest counterexample, and what
  the implementation did on the same steps. Bind them as checks that write to `{evidence_dir}`, for example
  `intent --format json explore <file> > {evidence_dir}/explore.json` and `intent --format json replay <trace> --binding <b> > {evidence_dir}/replay.json`.
  The check fails on a counterexample (unless clauses were left out with `--without`), an unfinished search, or a trace the implementation
  reproduces. Each check's latest replay is listed, so a
  check on a deliberately broken implementation hides none on the real one (PDR-036). None of it counts as acceptance of a clause. Needs intent-lang 0.6.0 or later
- `popsicle product changes <product> [--base <commit>] [--head <commit>] [--run <run_id>] [--lang en|zh-cn]` — what the
  product's requirements promise differently, as Markdown for a pull request: calls that may now be refused, promises that
  got weaker, changes whose direction could not be determined and why, then what is accepted or promised in addition.
  Default base: where the run started, else where the branch left the remote default branch; default head: the working tree.
  `--format json` adds the `intent.impact` artifact; with `--run` it is kept among the run's evidence. Needs an intent-lang
  that writes `intent.impact` version 2.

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

### Team mode（ADR-042）

Share one workspace across machines: the engine (gates, guards, boundary checks) still runs here; the state db, stage
documents and gate evidence live on a team host (`popsicle-team`), reached over an SSH tunnel.

- `popsicle team connect <url> [--token <t>]` — switch this checkout's workspace to the host (token kept in
  `$POPSICLE_HOME/team-tokens.json`, or `POPSICLE_TEAM_TOKEN`); a local db with issues must be imported on the host first
- `popsicle team status` — host, latency, schema match, synced files, conflicts
- `popsicle team sync` — pull and push state files now (every command already does both)
- `popsicle team resolve <path> --keep mine|theirs` — settle a `sync-conflict` (the host copy waits in `<path>.theirs`)
- `popsicle team disconnect` — back to a local db (the host keeps the shared state)

What the host answered is kept here and used again only while its data version, asked for by every command, is the same.
A question changed on two machines is merged by content (PDR-029); only the same thing set to different values is a
`sync-conflict`. Topics and the order of issues are in the state db, where every change is one transaction. A first `connect` that is interrupted goes on where it stopped.

Unreachable host, bad token or a different storage version fail the command (`team-unreachable`, `team-auth`,
`team-schema`); nothing is queued offline. Store API: `crates/api-spec/store.yaml`; contract suite:
`cargo test -p api-spec --test store` with `POPSICLE_STORE_URL` / `POPSICLE_STORE_TOKEN`.

### Session（ADR-035）

- `popsicle session start [--label <name>]` — register this agent / terminal; then `export POPSICLE_SESSION=<id>`
- `popsicle session list` — open sessions with their live claims
- `popsicle session end [--session <id>]` — end a session and release its claims

Parallel work: `popsicle next` says what can be done; one issue per worktree (`issue start <KEY> --worktree`), one session per agent; claim a stage before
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
`pipelines/`). Everything else is in `$POPSICLE_HOME/workspaces/<workspace_id>/`: `state.db` (WAL; issues, topics,
dependencies, runs, stage progress, documents), `runs/<run>.evidence.json`, `artifacts/<run>/` (with `pack.json`, what the run is locked to), `artifacts/_packs/` (chosen packs),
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
  accept-red: {run: "<acceptance command with intent accept run --expect fail, reports in {evidence_dir}>"}
  contract: {skip: "<reason this project has no concept layer yet>"}
```

A check that writes `intent.acceptance_report` files into `{evidence_dir}` gets `acceptance` in its record: how many clauses
hold, failed, were never exercised, are left to a person, have no evidence, are blocked or skipped, with the reports'
schema versions, tools and own gate verdict (`policy`). `status` is the check's verdict; a lenient gate can pass with
unproven clauses, and `detail` then says how many. `null` means the reports do not tell (version 1 has no word on exercised
conditions). A report version popsicle does not know fails the check.

`accept-red` gates the first stage, `red`, of `feature-delivery`, `fix-regression` and `migration-slice-delivery` (PDR-022): bindings are written,
the behaviour is not. The engine judges it by clause, not by exit code, `assert` or totals. The wanted intents are the `related_intents` of the issue's
tasks (all reported ones when there are none). It is red when every wanted intent is in the reports and at least one of its clauses was seen to be
violated, or all of them are left to a person. **Seen** means that the operation ran and its result is wrong: the report says `failure.origin: violation`
(PDR-033). A test that broke in its set-up, its binding, the call or reading the state shows nothing, so what is not implemented yet has to do nothing and
return, not throw. Reports of intent-lang 0.6.0 and before do not say why a clause failed; they are read, and are no proof of red: run the check again with
0.7.0 or later. No report, clauses that were never exercised or are blocked, and failures of other intents are not red either. The record's `red` lists the
violated clauses, those that hold already, and those nothing was shown about (`not_shown`). When `accept` passes later in the run, each clause
that was red has to pass too. Projects without acceptance `skip` both checks.

`accept` is also compared with what earlier runs verified: per requirement file, with the last passed result on an ancestor commit. `coverage` in the
record gives the denominator (`clauses`), `lost` (held before, not shown now: including clauses the report no longer has, and files whose bindings
were deleted), `new_unproven`, `not_checked` (requirement files this run did not look at, with the commit they were last verified on) and
`first_time`. Losses are reported; `coverage: no-loss` on the check makes them fail it.

A check can take over an earlier result instead of running (PDR-015, PDR-017). It is off unless the check declares it:

```yaml
checks:
  unit:   {run: "make test", reuse: same-commit, environment: "uname -sm && rustc --version"}
  accept: {run: "<acceptance command> --base {base_sha} --out {evidence_dir}",
           evidence: "{evidence_dir}/report.json",
           reuse: same-commit, scope: "<quick command printing the units to verify, one per line>"}
```

`reuse: same-commit` reuses a result of any run of the workspace when all of this holds; otherwise the check runs:

- the worktree is clean (untracked files count) and was clean at the same commit while that result was produced;
- the result was executed (not itself reused), passed, and no later execution of the same check on that commit failed;
- the check's configuration and `{product}` are the same; `{stage}` and `{base_sha}` must match only when the
  configuration uses them, and `{base_sha}` no longer matters once `scope` is declared;
- its evidence file still exists with the recorded digest;
- it was executed in an equal environment. `environment` is a quick command printing what the result depends on besides the
  commit (tool versions, platform); its output must be the same, on whichever machine the check ran. Without `environment`
  only results executed on this machine count, and changing a tool there needs `--no-reuse`.

With `scope`, every unit it prints now must be in such a result; several runs may cover them together. A `scope` or
`environment` command that fails or prints nothing makes the check run. The record of a reused result has `reused_from` (run, stage, times,
evidence) and no command; `stage complete` reports it as `reused_checks`. `accept-red` always runs. Leave `reuse` off for
checks that depend on anything outside the repository, such as a staging environment. A command that reads
`POPSICLE_STAGE` instead of `{stage}` is taken to give the same result in every stage.

An unbound name fails the gate; `popsicle doctor` lists unbound names. Delivery pipelines may not
change `products/**/*.intent`, spec pipelines may not change `*.intent.bind.toml` (checked against
the run's base commit). Commits that are not the run's own do not count: commits naming another run
(`run: <id>` or `Run: <id>` in the message) and commits already integrated — reachable from another
run's product pin or from the remote default branch (`origin/HEAD`), as when the main line is merged
into the run's branch. Put `run: <run_id>` in every commit a run makes. A stage with a skill completes only when its document passes `doc check`
(including the skill's guards).

## Deferred & Removed Commands

**Deferred from the self-host MVP** (fail with a `deferred` error; do not use):
`module`, `skill`, `spec`, `namespace`, `prompt`, `git`, `memory`,
`registry`, `completions`.

**Removed permanently**: `checklist`, `item`, `sync` (PDR-001); `admin sync-intent-coder` (PDR-021: `popsicle pack install --built-in`).
Numbered fields of lists (`issue_0_key`, `doc_0_id`, `project_0_name`, `run_0_id`, `task_link_0_task_id`) are arrays now: `issues[0].key`,
`docs[0].id`, `projects[0].name`, `runs[0].id`, `tasks[0].task_id`.

Replacement practices until these are re-adjudicated:

| Missing capability | Do this instead |
|---|---|
| `memory save/list` | record decisions as PDR/ADR files under `products/<product>/decisions/`, gotchas in `docs/PROJECT_CONTEXT.md` |
| `context search` | `popsicle context` for progress; `rg` over `products/`, `docs/`, and the state directory's `artifacts/` for content |
| `doc summarize` | write a `## Summary` section directly in the artifact document |
| `git link` | reference the run id and doc ids in the commit message body |
| `checklist check` | `popsicle doc check <doc_id>` validates content/checkboxes; check items off by editing `- [ ]` → `- [x]` in the document |
| `pipeline verify` | `pipeline status --run <run_id> --format json` must show every stage `completed` and `run_status: completed`; then `issue close <key>` |
| spec/namespace creation | specs are the product ids under `products/`; create `products/<name>/` before the first issue |
