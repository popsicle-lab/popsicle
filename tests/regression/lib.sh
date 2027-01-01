# Sourced by every script here: the built binary, a directory of its own, and checks that say what is wrong.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
BIN="$ROOT/target/debug/popsicle"
cd "$ROOT"
[ -x "$BIN" ] || cargo build -p cli-ux -q
WORK="$(mktemp -d "${TMPDIR:-/tmp}/popsicle-regression.XXXXXX")"
SERVER_PID=""
cleanup() {
  [ -z "$SERVER_PID" ] || kill "$SERVER_PID" 2>/dev/null || true
  rm -rf "$WORK"
}
trap cleanup EXIT

fail() {
  echo "FAIL: $*" >&2
  exit 1
}
# has <what it is> <text> <part>...: every part is in the text
has() {
  local what="$1" text="$2" part
  shift 2
  for part in "$@"; do
    [[ "$text" == *"$part"* ]] || fail "$what lacks \`$part\`: ${text:0:400}"
  done
}
# lacks <what it is> <text> <part>...: none of them is
lacks() {
  local what="$1" text="$2" part
  shift 2
  for part in "$@"; do
    [[ "$text" != *"$part"* ]] || fail "$what has \`$part\`"
  done
}
# A state directory and an empty project of this script; nothing of the developer's is read or written.
fresh_project() {
  export POPSICLE_HOME="$WORK/home"
  unset POPSICLE_PROJECT POPSICLE_SESSION
  mkdir -p "$WORK/project"
  cd "$WORK/project"
}
field() {
  python3 -c 'import json,sys; print(json.loads(sys.stdin.read())[sys.argv[1]])' "$1"
}
