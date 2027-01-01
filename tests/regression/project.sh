#!/usr/bin/env bash
# A new project: init, its configuration, several registered projects, and what an agent is told at the start of a run.
. "$(dirname "$0")/lib.sh"
fresh_project

has init "$("$BIN" init)" "workspace_ready: true"
# The repository keeps project.yaml and nothing else; state is under POPSICLE_HOME (ADR-034).
[ "$(ls -A .popsicle)" = project.yaml ] || fail "init left more than project.yaml: $(ls -A .popsicle)"
ls "$POPSICLE_HOME"/workspaces/*/state.db >/dev/null
has "a second init" "$("$BIN" init)" "workspace_ready: true"
has project.yaml "$(cat .popsicle/project.yaml)" products_dir
has AGENTS.md "$(cat AGENTS.md)" popsicle:project-config:start popsicle:agents:start "popsicle guide commands"
doctor="$("$BIN" doctor --format json)"
has doctor "$doctor" '"status":"ok"' '"dev_workspace":"false"' project_config_path '"products_dir":"products"'

mkdir -p products/shop docs
printf '# Project Context\n\n## 工程画像\n\nA shop in Rust.\n\n## 现在状态\n\nNot for the agent.\n' >docs/PROJECT_CONTEXT.md
key="$("$BIN" issue create --type bug --title t --product shop --pipeline fix-regression --format json | field key)"
[ "$key" = PROJ-1 ] || fail "the first issue is $key"
started="$("$BIN" issue start "$key" --format json)"
has "issue start" "$started" '"agent_context"' "Project preferences" "Project context" "A shop in Rust."
lacks "issue start" "$started" "Not for the agent."

# A pipeline of the bundled pack, at a stage that needs a person.
key="$("$BIN" issue create --type technical --title t --pipeline migration-bootstrap --format json | field key)"
run="$("$BIN" issue start "$key" --format json | field run_id)"
has "pipeline next" "$("$BIN" pipeline next --run "$run")" --confirm
has "doc create" "$("$BIN" doc create project-init --title plan --run "$run")" "artifact_file_exists: true"
# An unfilled document does not complete it, confirmed or not.
! refusal="$("$BIN" pipeline stage complete init --run "$run" --confirm 2>&1)" || fail "a stub completed the stage"
has "the refusal" "$refusal" doc-check:init
has "pipeline status" "$("$BIN" pipeline status --run "$run")" "current_stage: init"

# The configuration is what AGENTS.md and doctor say.
mkdir -p "$WORK/other"
(cd "$WORK/other" && "$BIN" init >/dev/null)
id="$(grep '^workspace_id:' "$WORK/other/.popsicle/project.yaml")"
printf 'version: 1\n%s\nagent:\n  language: zh-CN\npaths:\n  products_dir: products\n  default_product: cash-desk\nworkflow:\n  sync_agents_md: true\n' "$id" >"$WORK/other/.popsicle/project.yaml"
has sync-project-config "$(cd "$WORK/other" && "$BIN" admin sync-project-config --format json)" '"synced":"true"'
has "the other AGENTS.md" "$(cat "$WORK/other/AGENTS.md")" cash-desk 简体中文
grep -qiE '"agent_language":"zh-cn"' <<<"$("$BIN" doctor --project "$WORK/other" --format json)" || fail "doctor does not read the language"

"$BIN" project add "$WORK/project" --name alpha --format json >/dev/null
"$BIN" project add "$WORK/other" --name beta --format json >/dev/null
"$BIN" project use alpha --format json >/dev/null
has "project list" "$("$BIN" project list --format json)" alpha beta
cd "$WORK"
[ "$("$BIN" issue list --format json | field count)" = 2 ] || fail "the default project is not used"
[ "$("$BIN" issue list --project "$WORK/other" --format json | field count)" = 0 ] || fail "--project does not override it"
