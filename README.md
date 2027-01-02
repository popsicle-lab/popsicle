# Popsicle

**English** · [简体中文](README.zh-CN.md) | [Download](https://github.com/popsicle-lab/popsicle/releases/latest) · [MIT](LICENSE) · [![CI](https://github.com/popsicle-lab/popsicle/actions/workflows/ci.yml/badge.svg)](https://github.com/popsicle-lab/popsicle/actions/workflows/ci.yml)

**Your coding agent says "done." What actually passed?**

Popsicle is a local CLI and web dashboard for spec-driven development with AI coding agents.
It shows what each change requires, runs your project's checks before work can advance, and records
the results for review. Use your own agent or work directly in the CLI. No model or cloud account required.

[Quickstart](#quickstart) · [What gets checked](#what-gets-checked) · [Web UI](docs/web-ui.md) · [Choose a workflow](#choose-a-workflow) · [CLI reference](intent-coder/guides/commands.md)

![Popsicle home page of a sample shop: a question waits for a decision, five issues are under way, and one check is queued on the build machine](docs/images/en/home.png)

**Should an empty CSV have a header?** A rewritten exporter exits successfully on a day with no orders,
but writes zero bytes. The importer needs exactly one line: `order_id,total`.

With Popsicle, you record that decision in Git, give the agent an example to test, and make the test
a condition for finishing the change. The next person to touch the exporter can find both the rule
and the reason for it without digging through a chat transcript.

## Quickstart

### Install

On **macOS** (Apple Silicon or Intel) or **Linux x86-64**:

```bash
curl -fsSL https://raw.githubusercontent.com/popsicle-lab/popsicle/main/scripts/install.sh | bash
export PATH="$HOME/.local/bin:$PATH"
popsicle --version
```

The [installer](scripts/install.sh) verifies SHA-256 checksums and installs `popsicle` and the
[pinned `intent` CLI](packaging/intent-lang-pin.toml) in `~/.local/bin`. The web UI and workflow
templates are built into the release binary.

- **Windows x64 or Linux ARM64:** Download the [Popsicle archive](https://github.com/popsicle-lab/popsicle/releases/latest)
  and the matching [intent binary](https://github.com/popsicle-lab/intent-lang/releases). Put both on `PATH` as `popsicle` and `intent`.
- **From source:** Run `scripts/install.sh --from-source` in this checkout with Rust installed. Install npm first to include the web UI.

### Start your first change

Try the CSV example in a new Git repository. An **issue** describes the change, a **pipeline** lists
its stages, and `issue start` creates a **run** you can follow in the browser or terminal.

```bash
git init -q popsicle-demo && cd popsicle-demo
popsicle init
mkdir -p products/reports
popsicle doctor --format json

popsicle issue create --type technical --product reports \
  --pipeline feature-spec --title "Keep column headers in empty CSV reports"
popsicle issue start PROJ-1
popsicle ui
```

Open **Runs** in the browser. `PROJ-1` is at `prd` (product requirements), the first of three stages in
[`feature-spec`](intent-coder/pipelines/feature-spec.pipeline.yaml). This is where you decide what
the exporter should do, before anyone writes code. In an existing workspace, use the issue key
returned by `issue create`.

`init` creates `.popsicle/project.yaml` and updates the managed sections of `AGENTS.md`.
The `reports` directory gives the example a product to work on. Seeing `checks_unbound` in
`doctor` is normal: a fresh workspace doesn't know how to run your tests yet.

**Using a coding agent?** Open the demo repository in your editor and try this prompt:

> Read AGENTS.md and continue PROJ-1. When there are no orders, the CSV must contain only the
> header `order_id,total`. Use `popsicle pipeline next` to find the required files. Draft the
> decision and an acceptance example, then stop for my review.

<details>
<summary>Try it without an agent: find out what blocks the first stage</summary>

Instead of handing off to an agent, replace `RUN_ID` with the `run_id` printed by `issue start`:

```bash
popsicle pipeline next --run RUN_ID --format json
popsicle doc create prd-writer --title "Empty CSV reports" --run RUN_ID
popsicle doc check doc-1 --format json
```

The last command **should fail** with `status: failed`. `doc-1` is the first document in this fresh workspace.
Use `guard_failures` to identify required sections and checklists, replace the placeholders in the file
at `file_path`, and run `doc check` again.

Now look at `lands_at` in `pipeline next`. The stage also requires a product decision record in the
repository, for example `products/reports/decisions/pdr/PDR-001-empty-report.md`. A passing stage
document alone doesn't satisfy that requirement.

</details>

## What gets checked

The idea behind **Intent-Driven Development (IDD)** is that a requirement outlives the issue that
introduced it. Keep the behavior, the decision behind it, and the way to test it close to the code.

| Question | How Popsicle helps |
|---|---|
| Do the requirements conflict? | The spec workflow turns a user task into a decision record and a checkable `.intent` rule. [intent-lang](https://github.com/popsicle-lab/intent-lang) uses Z3 to look for contradictions in the modeled rules. |
| Would a test catch the bug? | Delivery starts with a `red` stage: with `accept-red` bound, popsicle checks clause by clause that the new behavior is missing **before** implementation, and later that the same clauses pass. |
| Does the implementation work? | The delivery workflow runs the project's `unit` and `accept` checks. For the CSV, test the actual header and the absence of data rows, not just the exit code. |
| Can a reviewer verify the result? | `pipeline status` shows the recorded checks, commands, exit codes, and commits. Human approval is separate: even `auto` cannot turn a failed check into a pass. |

**A consistent spec doesn't prove the code works.** Tests exercise the implementation; people decide
whether the requirements cover the right cases. With a Git baseline, Popsicle also checks the diff:
delivery runs can't change `products/**/*.intent`, and spec runs can't change `*.intent.bind.toml`
acceptance bindings.

### A rule you can trace

This repository follows the same workflow. When a stage requires a file in the repository (`lands_at`),
writing "decision recorded" in a progress note isn't enough. Here's the key line from our spec:

```text
require landed: s.landed == s.declared else reject
```

Every required artifact must be present. With a Git baseline, a decision record left over from an
earlier run doesn't count. Follow that behavior from request to regression test:

[user task](products/cli-ux/tasks/daily-ops/T-CU-0026-stage-complete-landed-artifacts.md) →
[decision](products/cli-ux/decisions/pdr/PDR-014-stage-completion-machine-checkable.md) →
[formal rule](products/cli-ux/intents/acceptance.intent#L440-L445) →
[test](crates/cli-ux/tests/local_workspace.rs#L1348-L1388)

### See what is promised, and what was tested

The product page reads your requirements and the recorded results. Each rule shows whether it **holds**,
**held before**, is **violated**, is **unproven**, or has **no evidence**. Only what was verified on what you have checked out holds.

![Product page of the sample shop: most rules hold, one guardrail is unproven, and the Refund capability has nothing promised yet](docs/images/en/product-map.png)

Here, shipping was tested. The rule that a cancelled order is never shipped has no acceptance evidence,
so that promise stays unproven. Nobody has promised anything about refunds. The [web UI tour](docs/web-ui.md)
shows the other pages.

## Choose a workflow

Start small. A bug fix doesn't need the same stages as a new product.

| Your goal | Pipeline |
|---|---|
| Restore known behavior | [`fix-regression`](intent-coder/pipelines/fix-regression.pipeline.yaml) to reproduce, fix, and verify |
| Add a feature | [`feature-spec`](intent-coder/pipelines/feature-spec.pipeline.yaml) to agree on the behavior, then a separate [`feature-delivery`](intent-coder/pipelines/feature-delivery.pipeline.yaml) run to implement it |
| Start a new product | [`product-greenfield-spec`](intent-coder/pipelines/product-greenfield-spec.pipeline.yaml) to turn a brief into tasks and rules |
| Migrate a legacy system | [`migration-bootstrap`](intent-coder/pipelines/migration-bootstrap.pipeline.yaml) once, then [`migration-preserve`](intent-coder/pipelines/migration-preserve.pipeline.yaml) to compare old and new outputs one slice at a time |

### Connect your tests

In a real project, map the checks your pipeline needs to commands in `.popsicle/project.yaml`.
For example, a project with these two Make targets can run `fix-regression` with:

```yaml
checks:
  unit: {run: "make test"}
  accept: {run: "make acceptance"}
  accept-red: {skip: "no acceptance bindings yet"}
```

`accept-red` belongs to the first stage, `red`, which shows that the new test fails before you write the fix.
It reads intent-lang acceptance reports and needs intent-lang 0.7.0 or later, which tells behavior that was seen to be
wrong from a test that broke; only the first counts. Until your project has such reports, skip the check and say why.

`pipeline next` lists the current stage's guides, templates, and checks. `pipeline stage complete`
runs the checks and blocks the stage if a required check is unbound. See [named checks](intent-coder/guides/commands.md#named-checks-gates)
for spec validation, acceptance reports, and explicit skips with reasons.

Checks can also [be reused on the same commit](intent-coder/guides/commands.md#named-checks-gates), [run in a background queue](intent-coder/guides/commands.md#queuepdr-020)
that survives a closed terminal, or [run on GitHub Actions](intent-coder/guides/commands.md#mainline-and-external-evidencepdr-025).

Repeat for each stage. When `popsicle pipeline status --run <id>` reports `run_status: completed`,
close the issue with `popsicle issue close <key>`.

### Work across sessions

- **Find the next step.** `popsicle next` names an issue you can work on now, or says what the others are waiting for.
- **Deliver several issues together.** A [topic](intent-coder/guides/commands.md#topic-dependencies-and-nextpdr-023) gives them one worktree, one branch, and one acceptance run. Until it is closed you can add more issues with `popsicle topic add`. `popsicle next` stays with it until it is verified, pushed, and merged.
- **Leave decisions to people.** An agent records a question with `popsicle decision ask`. The issues it affects wait until someone answers.
- **Check that it's really over.** `popsicle wrapup <key>` looks for unpushed commits, open questions, and whether the pull request was merged.
- **Hand off work.** `popsicle run note` leaves the next session a note. `popsicle context` shows active work, recent conclusions, and open items.
- **Run agents in parallel.** After committing `.popsicle/project.yaml`, use `popsicle issue start <key> --worktree` for each issue. Give each agent a [session](intent-coder/guides/commands.md#sessionadr-035) and claim a stage so another session can't complete it.
- **Know where the data lives.** Product tasks, requirements, and decisions live in `products/`. Local checkouts with the same workspace ID share state and evidence under `~/.popsicle/workspaces/`. [Cross-machine sharing](intent-coder/guides/commands.md#team-modeadr-042) needs a separate team server. `popsicle cache` shows what takes up space on this machine and removes what can be made again, never records.
- **Integrate your tools.** Use `--format json` for scripts or `popsicle serve` for the [local HTTP API](crates/api-spec/openapi.yaml) used by the dashboard.

## Explore and contribute

Run `popsicle guide commands`, `popsicle guide pipelines`, or `popsicle guide skills` for the reference
that ships with your version. The bundled [intent-coder](intent-coder/README.md) package contains the
workflows, guides, and templates. Many of the detailed guides are in Chinese.

Have a workflow that doesn't fit? [Open an issue](https://github.com/popsicle-lab/popsicle/issues/new)
with a concrete example, or see [CONTRIBUTING.md](CONTRIBUTING.md) to build and test Popsicle locally.
