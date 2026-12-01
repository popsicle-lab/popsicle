#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../../../.."
# Amended by ADR-038 (PROJ-109): the web UI is embedded into the CLI.
(cd ui && npm ci --silent && npm run build --silent)
cargo build -p cli-ux -q
echo "golden-003 ok (ui npm build + embedded web UI)"
