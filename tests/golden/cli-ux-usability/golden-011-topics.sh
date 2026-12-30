#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../../.."

# Three issues, one worktree, one acceptance; dependencies hold and a failure
# holds everyone back (PDR-023).
cargo test -p cli-ux --test topic -- --nocapture
echo "golden-011 ok (topics, dependencies and joint acceptance)"
