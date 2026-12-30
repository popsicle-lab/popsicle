#!/usr/bin/env bash
# Executable acceptance of popsicle's own requirements (PDR-022).
#
#   scripts/accept.sh <report-dir> [--only <name>] [extra `intent accept run` flags]
#
# Runs every crates/accept/*.intent.bind.toml and writes one report each to
# <report-dir>/<name>.json. Exit code: 0 all gates pass, 1 some do not, 2 a
# run could not be carried out (its report is then missing).
#
# <name>.coverage.json maps tests written by hand in crates/accept/src to the
# clauses they put to the test; their results go into the same report.
set -uo pipefail
cd "$(dirname "$0")/.."

out="${1:?usage: scripts/accept.sh <report-dir> [--only <name>] [flags]}"
shift
only=""
if [ "${1:-}" = "--only" ]; then
  only="$2"
  shift 2
fi
intent="${INTENT_BIN:-intent}"
work="$(mktemp -d)"
# Generated tests are not kept: old ones would not compile after a change.
trap 'rm -rf "$work" crates/accept/tests' EXIT
mkdir -p "$out"

rm -rf crates/accept/tests
cargo test -q -p accept --lib -- --format=pretty >"$work/by-hand.log" 2>&1
if ! grep -q "^test result:" "$work/by-hand.log"; then
  echo "crates/accept does not build" >&2
  tail -40 "$work/by-hand.log" >&2
  exit 2
fi

code=0
for binding in crates/accept/*.intent.bind.toml; do
  name="$(basename "$binding" .intent.bind.toml)"
  if [ -n "$only" ] && [ "$only" != "$name" ]; then
    continue
  fi
  file="$(sed -n 's|^intent_file = "../../\(.*\)"$|\1|p' "$binding")"
  coverage=()
  if [ -f "crates/accept/$name.coverage.json" ]; then
    python3 - "crates/accept/$name.coverage.json" "$work/by-hand.log" >"$work/$name.coverage.json" <<'PY'
import json, re, sys
clauses, log = json.load(open(sys.argv[1])), open(sys.argv[2]).read()
found = dict(re.findall(r"^test (\S+) \.\.\. (\w+)", log, re.M))
status = {"ok": "passed", "FAILED": "failed"}
print(json.dumps({"kind": "intent.external_coverage", "source": "by-hand", "results": [
    {"clause": clause, "test": test, "status": status.get(found.get(test), "skipped")}
    for test, ids in clauses.items() for clause in ids]}))
PY
    coverage=(--coverage "$work/$name.coverage.json")
  fi
  rm -rf crates/accept/tests
  "$intent" accept run "$file" --binding "$binding" ${coverage[@]+"${coverage[@]}"} \
    --out "$work/$name" --gate lenient "$@" \
    >"$work/$name.log" 2>&1
  status=$?
  if [ "$status" -gt 1 ]; then
    echo "$name: could not be carried out" >&2
    tail -40 "$work/$name.log" >&2
    code=2
    continue
  fi
  cp "$work/$name/acceptance_report.json" "$out/$name.json"
  python3 - "$out/$name.json" "$name" <<'PY'
import json, sys
report = json.load(open(sys.argv[1]))
print(sys.argv[2], json.dumps(report["summary"]), report["gate"]["verdict"])
for clause in report["clauses"]:
    if clause["status"] == "failed":
        print("  failed", clause["id"], "-", clause.get("detail", "")[:300])
PY
  if [ "$status" -ne 0 ] && [ "$code" -eq 0 ]; then
    code=1
  fi
done
exit "$code"
