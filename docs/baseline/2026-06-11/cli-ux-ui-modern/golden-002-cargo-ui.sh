#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../../../.."
# Amended by ADR-038 (PROJ-109): no ui feature; the build embeds ui/dist.
cargo build -p cli-ux -q
echo "golden-002 ok (cargo build with embedded web UI)"
