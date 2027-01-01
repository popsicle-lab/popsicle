#!/usr/bin/env bash
# run-all.sh [<name>...]: what `make check` does not cover. Goes on after a failure and lists every result.
set -uo pipefail
cd "$(dirname "$0")"
names=("$@")
[ $# -gt 0 ] || names=(pack cli project install web requirements)
(cd ../.. && cargo build -p cli-ux -q) || exit 2
failed=0
for name in "${names[@]}"; do
  echo "==> $name"
  if [ -f "$name.sh" ] && bash "$name.sh"; then
    echo "ok    $name"
  else
    echo "FAILED $name"
    failed=$((failed + 1))
  fi
done
echo "regression: $((${#names[@]} - failed)) ok, $failed failed"
[ "$failed" -eq 0 ]
