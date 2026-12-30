#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../../.."

# Red is a violated clause, green is the same one, a deleted binding is a
# loss (PDR-022); our own requirements hold and planted mistakes are noticed.
cargo test -p cli-ux --test quality -- --nocapture
make accept
make accept-mutants
echo "golden-010 ok (red, green, coverage and our own acceptance)"
