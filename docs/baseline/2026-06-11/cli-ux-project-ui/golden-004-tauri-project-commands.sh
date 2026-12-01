#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../../../.."
# Amended by ADR-038/040 (PROJ-109): project commands are HTTP API endpoints now.
cargo build -p cli-ux -q
rg -q '"/v1/views/projects"' crates/cli-ux/src/serve/routes.rs
rg -q 'open_project_cmd|list_registered_projects|pick_project_directory|get_active_project' ui/src/lib/api.ts
rg -q 'last_opened_at|open_project|resolve_ui_startup_root' crates/cli-ux/src/global_config.rs
echo "golden-004 ok (web UI project commands mapped to the HTTP API)"
