#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../../../.."

test -f ui/src/pages/SettingsView.tsx
# Amended by ADR-038 (PROJ-109): settings go through /v1/project/config.
grep -q 'get_project_config' ui/src/lib/api.ts
grep -q '"/v1/project/config"' crates/cli-ux/src/serve/routes.rs
grep -q 'kind: "settings"' ui/src/App.tsx

cd ui && npm run build --silent

echo "golden-005 ok (Settings UI page + API + build)"
