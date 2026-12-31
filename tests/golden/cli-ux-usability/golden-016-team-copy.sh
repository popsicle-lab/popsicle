#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../../.."

# What the host has not changed is not asked for again and never outdated,
# records changed on two machines are merged, and cleaning the cache removes
# no record (PDR-029).
cargo test -p cli-ux --test team_mode -- --nocapture
cargo test -p cli-ux --lib cache::
cargo test -p cli-ux --lib merge::
echo "golden-016 ok (team copy, merged records, cache)"
