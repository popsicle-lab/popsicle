#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../../../.."

# Amended by ADR-034 (PROJ-102): state lives in $POPSICLE_HOME/workspaces/<id>/;
# doctor reports the SQLite backend there, and the repository holds no state db.
OUT="$(./target/debug/popsicle doctor --format json)"
STATE="$(echo "$OUT" | sed -n 's/.*"state_path":"\([^"]*\)".*/\1/p')"
echo "$OUT" | grep -q "\"storage_backend\":\"sqlite ($STATE/state.db)\"" \
  || { echo "FAIL: doctor does not report sqlite backend: $OUT" >&2; exit 1; }
test -f "$STATE/state.db" || { echo "FAIL: state.db missing" >&2; exit 1; }
test ! -e .popsicle/state.db || { echo "FAIL: state.db in the repository" >&2; exit 1; }
echo "golden-005 ok (doctor reports sqlite backend)"
