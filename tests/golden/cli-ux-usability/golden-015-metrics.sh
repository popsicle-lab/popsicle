#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../../.."

# Figures come with their totals, reused results are no executions, and
# material for upstream holds no secrets and is not sent (PDR-027).
cargo test -p cli-ux --test metrics -- --nocapture
echo "golden-015 ok (metrics and problem reports)"
