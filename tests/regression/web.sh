#!/usr/bin/env bash
# The web UI: its pages rendered with answers of the API (ADR-051, ADR-052), and the build that the CLI embeds.
. "$(dirname "$0")/lib.sh"

[ -d ui/node_modules ] || (cd ui && npm ci --silent)
node ui/scripts/check-workflow-ui.mjs
for layout in shell issues runs-and-products; do node ui/scripts/check-layout.mjs "$layout"; done

grep -q pushState ui/src/app/router.ts || fail "going to a page does not change the address"
grep -q CommandPalette ui/src/App.tsx || fail "the command palette is not in the shell"
grep -rq "<WorkspaceSwitcher" ui/src || fail "no workspace switcher"
# Both ends of what the shell and the settings ask for.
routes="$(cat crates/cli-ux/src/serve/routes.rs)"
asked="$(cat ui/src/lib/api.ts ui/src/hooks/useApi.ts)"
for endpoint in /v1/views/projects /v1/views/workspaces /v1/project/config; do
  has "the API" "$routes" "\"$endpoint\""
  has "the web UI" "$asked" "$endpoint"
done
grep -q 'config.workflow_profile' ui/src/pages/SettingsView.tsx || fail "the settings do not show workflow_profile"

(cd ui && npm run build --silent >"$WORK/build.log" 2>&1) || fail "$(tail -20 "$WORK/build.log")"
for used in has_architecture_md unresolved_intents task_links workflow_profile; do
  grep -rqF "$used" ui/dist/assets || fail "the built UI does not use $used"
done
cargo build -p cli-ux -q
