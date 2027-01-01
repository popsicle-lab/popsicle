# Contributing to popsicle

popsicle is developed with popsicle itself: every change goes through an Issue and a pipeline run.
The full agent workflow is in [`AGENTS.md`](AGENTS.md); this page is the short version for humans.

## 1. Build and check

```bash
cargo build -p cli-ux            # ./target/debug/popsicle
make check                       # fmt + clippy + test, all -Dwarnings (CI runs the same)
make regression                  # what make check does not cover (needs intent on PATH; takes long)
make intent                      # Z3 intent validation of products/
make accept                      # executable acceptance of popsicle's own requirements
make accept-mutants              # plant mistakes and see that the acceptance catches them
make build-ui                    # web UI build, embedded into the CLI
make install-hooks               # pre-commit: fmt / clippy / test
```

`intent` (intent-lang) must be on `PATH` for requirement checks: install the release binary pinned in
[`packaging/intent-lang-pin.toml`](packaging/intent-lang-pin.toml) with `make install-intent` (`scripts/install.sh --intent-only`).

## 2. Make a change

```bash
./target/debug/popsicle issue create --type <product|technical|bug|idea> --title "…" \
  --product <cli-ux|skill-runtime|artifact-system|telemetry> --pipeline <name> --format json
./target/debug/popsicle issue start <KEY> [--worktree]
./target/debug/popsicle pipeline next --run <run_id>
```

- Pick the pipeline with `popsicle guide pipelines`: spec changes (`.intent`, tasks, decisions)
  go through a spec pipeline (`feature-spec`, `feature-arch-spec`, `doc-retro-spec`); code goes through
  `feature-delivery`, `fix-regression` or `platform-refactor`. Delivery pipelines may not change `products/**/*.intent`.
- Each stage document must pass `popsicle doc check`; stage gates run `make check` / `make intent` themselves.
- Parallel work: one worktree per issue (`issue start --worktree`) or per topic, one session per agent (`popsicle session start`).
- Reference the run id in the commit message body (`run: <run_id>`).

## 3. Where things live

| Path | Content |
|---|---|
| `crates/` | `cli-ux` (CLI, HTTP API, web UI embedding), `skill-runtime`, `artifact-system`, `storage`, `telemetry`, `api-spec`, `accept` (acceptance bindings) |
| `ui/` | web UI (Vite + React), served by `popsicle serve` |
| `products/<product>/` | living docs: `PRODUCT.md`, `ARCHITECTURE.md`, `tasks/`, `intents/`, `decisions/` |
| `intent-coder/` | the bundled skills, pipelines and tools (embedded into the binary) |
| `docs/` | charter, glossary, project context, cross-product decisions, [web UI tour](docs/web-ui.md) with its screenshots |
| `tests/regression/` | regression scripts over the built binary and web UI (`make regression`) |

## 4. Rules

- Decision records (`decisions/adr`, `decisions/pdr`) are append-only: supersede, don't edit.
- Living docs are written in the present tense; history lives in decision records and git.
- No backward-compatibility code: one final design, no migration shims.
- Agents never fill `[TBD]` placeholders with invented content.
