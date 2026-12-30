#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../../.."

# Packs are locked per run, a missing or altered one blocks, and the work
# order carries its own instructions (PDR-021).
cargo test -p cli-ux --test packs -- --nocapture
echo "golden-009 ok (packs and work orders)"
