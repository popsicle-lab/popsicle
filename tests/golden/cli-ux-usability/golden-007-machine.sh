#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../../.."

# Two projects share one registered machine; pausing it refuses both, and a
# project that is not linked may not use it (PDR-016).
cargo test -p cli-ux --test machine -- --nocapture
echo "golden-007 ok (one machine shared by projects)"
