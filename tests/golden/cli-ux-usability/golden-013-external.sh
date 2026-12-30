#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../../.."

# A workflow's result counts for exactly its commit, check and files; a merge
# is blamed only when it is the only one (PDR-025).
cargo test -p cli-ux --test external -- --nocapture
echo "golden-013 ok (mainline and external evidence)"
