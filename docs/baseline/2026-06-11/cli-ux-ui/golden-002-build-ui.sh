#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../../../.."

# Amended by ADR-038 (PROJ-109): the web UI is embedded into the CLI; no ui feature.
(cd ui && npm ci && npm run build)
cargo build -p cli-ux
echo "golden-002 ok"
