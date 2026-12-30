#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../../.."

# Promises, evidence and its absence; findings of other commits say so
# (PDR-024). popsicle reads no .intent text itself.
cargo test -p cli-ux --test product_map -- --nocapture
if grep -rnE 'strip_prefix\("(intent|safety) "\)' crates/cli-ux/src | grep -v 'intent_cli.rs'; then
  echo "requirements are read through intent-lang, not parsed here" >&2
  exit 1
fi
echo "golden-012 ok (product map)"
