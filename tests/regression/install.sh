#!/usr/bin/env bash
# scripts/install.sh from a release archive, with the pinned intent verified by its sha256 (PDR-011), without a network;
# the git hook; the workflow files.
. "$(dirname "$0")/lib.sh"

bash -n scripts/install.sh
bash -n hooks/pre-commit
usage="$(scripts/install.sh --help)"
has "install.sh --help" "$usage" --prefix --uninstall
lacks "install.sh --help" "$usage" --no-ui --no-completions

# The installer's view of a checkout, with the pin pointing at a server of our own.
port=$((20000 + RANDOM % 20000))
release="$WORK/srv/releases/download/v9.9.9"
mkdir -p "$WORK/repo/scripts" "$WORK/repo/crates/cli-ux" "$WORK/repo/packaging" "$release"
cp scripts/install.sh "$WORK/repo/scripts/"
touch "$WORK/repo/crates/cli-ux/Cargo.toml"
printf '[intent]\nrepo = "http://127.0.0.1:%s"\nversion = "v9.9.9"\n' "$port" >"$WORK/repo/packaging/intent-lang-pin.toml"
case "$(uname -s)/$(uname -m)" in
  Darwin/arm64) target=aarch64-apple-darwin asset=intent-macos-aarch64 ;;
  Darwin/x86_64) target=x86_64-apple-darwin asset=intent-macos-x86_64 ;;
  *) target=x86_64-unknown-linux-gnu asset=intent-linux-x86_64 ;;
esac
printf '#!/bin/sh\necho "intent 9.9.9 (fake)"\n' >"$release/$asset"
(cd "$release" && (sha256sum "$asset" 2>/dev/null || shasum -a 256 "$asset") >"$asset.sha256")
(cd "$WORK/srv" && exec python3 -m http.server "$port" --bind 127.0.0.1 >/dev/null 2>&1) &
SERVER_PID=$!
disown
for _ in $(seq 50); do curl -fs "http://127.0.0.1:$port/" >/dev/null 2>&1 && break; sleep 0.1; done

tar -czf "$WORK/popsicle-$target.tar.gz" -C "$ROOT/target/debug" popsicle
bash "$WORK/repo/scripts/install.sh" --archive "$WORK/popsicle-$target.tar.gz" --prefix "$WORK/bin" >"$WORK/install.log"
has "the installed intent" "$("$WORK/bin/intent" --version)" 9.9.9
fresh_project
git init -q
has "init by the installed popsicle" "$("$WORK/bin/popsicle" init --format json)" '"status":"ok"'
has "doctor by the installed popsicle" "$("$WORK/bin/popsicle" doctor --format json)" '"status":"ok"'

echo "$(printf '0%.0s' $(seq 64))  $asset" >"$release/$asset.sha256"
! bash "$WORK/repo/scripts/install.sh" --intent-only --prefix "$WORK/bin2" >"$WORK/bad.log" 2>&1 || fail "a sha256 mismatch was accepted"
has "the refusal" "$(cat "$WORK/bad.log")" "sha256 mismatch"

# In a repository of its own, not in this one.
cp -R "$ROOT/Makefile" "$ROOT/hooks" .
make -s install-hooks
[ -x .git/hooks/pre-commit ] || fail "make install-hooks installed nothing"

cd "$ROOT"
python3 - <<'PY'
try:
    import yaml
except ImportError:
    raise SystemExit("FAIL: the workflow files cannot be read: python3 needs PyYAML")
ci = yaml.safe_load(open(".github/workflows/ci.yml"))
steps = str(ci["jobs"]["check"]["steps"])
assert all(s in steps for s in ("fmt", "clippy", "test")), "ci.yml lacks one of fmt, clippy, test"
jobs = yaml.safe_load(open(".github/workflows/release.yml"))["jobs"]
targets = {m["target"] for m in jobs["build"]["strategy"]["matrix"]["include"]}
assert {"aarch64-apple-darwin", "x86_64-unknown-linux-gnu"} <= targets, f"release.yml builds only {targets}"
assert "release" in jobs, "release.yml publishes nothing"
PY
