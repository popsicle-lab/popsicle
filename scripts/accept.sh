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
# clauses they put to the test; their results go into the same report. One that
# fails at a `claim!` shows a violation, one that panics elsewhere broke.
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

# run_binding [--no-origin] [flags]: the requirements `$file` by `$binding`.
run_binding() {
  local origin="" coverage=()
  if [ "${1:-}" = "--no-origin" ]; then
    origin="$1"
    shift
  fi
  if [ -n "$by_hand" ]; then
    python3 - "$by_hand" "$work/by-hand.log" $origin >"$work/$name.coverage.json" <<'PY'
import json, re, sys
clauses, log = json.load(open(sys.argv[1])), open(sys.argv[2]).read()
found = dict(re.findall(r"^test (\S+) \.\.\. (\w+)", log, re.M))
said = dict(re.findall(r"^---- (\S+) stdout ----\n(.*?)(?=^---- |^failures:|\Z)", log, re.M | re.S))
status = {"ok": "passed", "FAILED": "failed"}
def result(clause, test):
    r = {"clause": clause, "test": test, "status": status.get(found.get(test), "skipped")}
    if r["status"] == "failed":
        why = said.get(test, "")
        r["detail"] = " ".join(why.split())[:300]
        # Only what a test claims of the requirement (`accept::claim!`) says
        # that it is violated; any other panic is a test that broke (PDR-033).
        if "the requirement is violated: " in why and len(sys.argv) < 4:
            r["origin"] = "violation"
    return r
print(json.dumps({"kind": "intent.external_coverage", "source": "by-hand", "results": [
    result(clause, test) for test, ids in clauses.items() for clause in ids]}))
PY
    coverage=(--coverage "$work/$name.coverage.json")
  fi
  "$intent" accept run "$file" --binding "$binding" ${coverage[@]+"${coverage[@]}"} \
    --out "$work/$name" --gate lenient "$@" \
    >"$work/$name.log" 2>&1
}

code=0
for binding in crates/accept/*.intent.bind.toml; do
  name="$(basename "$binding" .intent.bind.toml)"
  if [ -n "$only" ] && [ "$only" != "$name" ]; then
    continue
  fi
  file="$(sed -n 's|^intent_file = "../../\(.*\)"$|\1|p' "$binding")"
  by_hand=""
  [ ! -f "crates/accept/$name.coverage.json" ] || by_hand="crates/accept/$name.coverage.json"
  rm -rf crates/accept/tests
  run_binding "$@"
  status=$?
  # intent-lang 0.6.0 does not know `origin`; it is written only with a failure.
  if [ "$status" -gt 1 ] && grep -q '"origin"' "$work/$name.coverage.json" 2>/dev/null &&
    grep -q "origin" "$work/$name.log"; then
    echo "$name: this intent cannot be told why a test failed; no proof of red" >&2
    run_binding --no-origin "$@"
    status=$?
  fi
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
    why = (clause.get("detail") or "")[:300]
    if clause["status"] == "failed":
        seen = (clause.get("failure") or {}).get("origin") == "violation"
        print("  failed" if seen else "  failed (the report does not say why)", clause["id"], "-", why)
    elif clause.get("gap") in ("errored", "not-run", "unattributed"):
        print("  the test broke", clause["id"], "-", why)
PY
  if [ "$status" -ne 0 ] && [ "$code" -eq 0 ]; then
    code=1
  fi
done
exit "$code"
