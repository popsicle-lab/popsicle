#!/usr/bin/env bash
# The command line of this checkout: what help offers, how errors read, and which binary and state it uses.
. "$(dirname "$0")/lib.sh"

help="$("$BIN" help)"
has help "$help" "status: ok" "ui [--project"
commands="$(sed -n '/^commands:/,/^deferred_commands:/p' <<<"$help")"
[ "$(wc -l <<<"$commands")" -gt 5 ] || fail "help lists no commands"
grep -qx ui <<<"$commands" || fail "help does not list ui"
for deferred in module skill spec namespace prompt git memory registry completions; do
  ! grep -qx "$deferred" <<<"$commands" || fail "help advertises the deferred command $deferred"
done
has "help as JSON" "$("$BIN" help --format json)" '"usage"' '"deferred_commands"'

code=0
error="$("$BIN" memory list --format json 2>&1 >/dev/null)" || code=$?
[ "$code" -eq 2 ] || fail "a deferred command exits with $code, not 2"
has "a deferred command" "$error" '"status":"error"' '"category":"deferred"' '"next":'

# The repository's own tool definition, over all products.
has intent-validate "$("$BIN" tool run intent-validate path=products)" "exit_code: 0"

doctor="$("$BIN" doctor --format json)"
has doctor "$doctor" '"current_workspace_binary_match":"true"'
state="$(field state_path <<<"$doctor")"
has doctor "$doctor" "\"storage_backend\":\"sqlite ($state/state.db)\""
[ -f "$state/state.db" ] || fail "no state.db in $state"
[ ! -e .popsicle/state.db ] || fail "state.db in the repository"

# The workflow smoke test keeps its hands off the real state.
count() { "$BIN" issue list --format json | field count; }
before="$(count)"
smoke="$(cargo test -p cli-ux --test smoke_workflow workspace_workflow_smoke_passes 2>&1)" || fail "$smoke"
has "the smoke test" "$smoke" "1 passed"
[ "$before" = "$(count)" ] || fail "the smoke test changed the real state"
