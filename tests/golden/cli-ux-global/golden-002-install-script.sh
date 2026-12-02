#!/usr/bin/env bash
# ReleaseInstallExposesCli (PDR-011): scripts/install.sh installs popsicle from a
# release archive and the pinned intent (sha256-verified), offline against a
# local server; a checksum mismatch must fail.
set -euo pipefail
cd "$(dirname "$0")/../../.."
ROOT="$(pwd)"

bash -n scripts/install.sh
test ! -e packaging/macos

cargo build -p cli-ux -q
WORK="$(mktemp -d /tmp/popsicle-install-golden.XXXXXX)"
SERVER_PID=""
trap '[[ -n "$SERVER_PID" ]] && kill "$SERVER_PID" 2>/dev/null; rm -rf "$WORK"' EXIT

# A copy of the checkout layout the installer expects, with the pin pointing at a local server.
PORT=$((20000 + RANDOM % 20000))
mkdir -p "$WORK/repo/scripts" "$WORK/repo/crates/cli-ux" "$WORK/repo/packaging" "$WORK/srv/releases/download/v9.9.9"
cp scripts/install.sh "$WORK/repo/scripts/install.sh"
touch "$WORK/repo/crates/cli-ux/Cargo.toml"
printf '[intent]\nrepo = "http://127.0.0.1:%s"\nversion = "v9.9.9"\n' "$PORT" > "$WORK/repo/packaging/intent-lang-pin.toml"
case "$(uname -s)/$(uname -m)" in
  Darwin/arm64) TARGET=aarch64-apple-darwin; ASSET=intent-macos-aarch64 ;;
  Darwin/x86_64) TARGET=x86_64-apple-darwin; ASSET=intent-macos-x86_64 ;;
  *) TARGET=x86_64-unknown-linux-gnu; ASSET=intent-linux-x86_64 ;;
esac
printf '#!/bin/sh\necho "intent 9.9.9 (fake)"\n' > "$WORK/srv/releases/download/v9.9.9/$ASSET"
(cd "$WORK/srv/releases/download/v9.9.9" && (sha256sum "$ASSET" 2>/dev/null || shasum -a 256 "$ASSET") > "$ASSET.sha256")
(cd "$WORK/srv" && exec python3 -m http.server "$PORT" --bind 127.0.0.1 >/dev/null 2>&1) &
SERVER_PID=$!
for _ in $(seq 1 50); do curl -fs "http://127.0.0.1:$PORT/" >/dev/null 2>&1 && break; sleep 0.1; done

tar -czf "$WORK/popsicle-$TARGET.tar.gz" -C "$ROOT/target/debug" popsicle
bash "$WORK/repo/scripts/install.sh" --archive "$WORK/popsicle-$TARGET.tar.gz" --prefix "$WORK/bin" > "$WORK/install.log"
"$WORK/bin/popsicle" --version | grep -q 'version'
"$WORK/bin/intent" --version | grep -q '9.9.9'

mkdir -p "$WORK/project" && (cd "$WORK/project" && git init -q && POPSICLE_HOME="$WORK/home" "$WORK/bin/popsicle" init --format json | grep -q '"status":"ok"')
(cd "$WORK/project" && POPSICLE_HOME="$WORK/home" "$WORK/bin/popsicle" doctor --format json | grep -q '"status":"ok"')

# A tampered asset is rejected.
echo "0000000000000000000000000000000000000000000000000000000000000000  $ASSET" > "$WORK/srv/releases/download/v9.9.9/$ASSET.sha256"
if bash "$WORK/repo/scripts/install.sh" --intent-only --prefix "$WORK/bin2" > "$WORK/bad.log" 2>&1; then
  echo "install.sh accepted a sha256 mismatch" >&2; exit 1
fi
grep -q 'sha256 mismatch' "$WORK/bad.log"

echo "golden-002 ok (install.sh: archive + pinned intent, sha256 verified)"
