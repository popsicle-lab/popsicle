#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../../.."

# Background checks survive a killed scheduler and a killed attempt, take
# turns on the machine's slots, and count only for their commit (PDR-020).
cargo test -p cli-ux --test queue -- --nocapture
echo "golden-008 ok (local queue)"
