#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../../../.."
# Amended by PDR-009 / ADR-041 (PROJ-117): v2 shell — router, workspace switcher, command palette.
for f in \
  ui/src/app/router.ts \
  ui/src/app/WorkspaceSwitcher.tsx \
  ui/src/app/CommandPalette.tsx \
  ui/src/components/LoadingState.tsx; do
  test -f "$f" || { echo "missing $f"; exit 1; }
done
grep -q 'history.pushState' ui/src/app/router.ts
grep -q '/v1/views/workspaces' ui/src/hooks/useApi.ts
grep -q 'CommandPalette' ui/src/App.tsx
echo "golden-003 ok (v2 shell modules)"
