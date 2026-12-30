#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../../.."

# Two runs on one commit: the second takes over the first run's passed check
# without running it; --no-reuse runs it again (PDR-015).
cargo test -p cli-ux --test check_reuse -- --nocapture
echo "golden-006 ok (check results reused on the same commit)"
