#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../../.."

# An open question holds its issue up, an event comes once, a delivery is
# finished when GitHub says so, traces stay apart from acceptance (PDR-026).
cargo test -p cli-ux --test coordination -- --nocapture
echo "golden-014 ok (decisions, events, wrap-up and traces)"
