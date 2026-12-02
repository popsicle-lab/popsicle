#!/usr/bin/env bash
# Install popsicle and the pinned intent-lang CLI (PDR-011).
#
#   curl -fsSL https://raw.githubusercontent.com/popsicle-lab/popsicle/main/scripts/install.sh | bash
#
# Default: download the latest GitHub release archive for this platform and the
# intent version pinned in packaging/intent-lang-pin.toml, verify both against
# their .sha256, install into ~/.local/bin.
#
# Options:
#   --version <vX.Y.Z>   install that popsicle release instead of the latest
#   --prefix <dir>       install directory (default: ~/.local/bin)
#   --from-source        build popsicle from this checkout (needs cargo; npm for the web UI)
#   --archive <file>     install popsicle from a local popsicle-<target>.tar.gz
#   --intent-only        install only intent
#   --no-intent          do not install intent
#   --uninstall          remove popsicle and intent from the install directory
#   -h, --help           show this help
set -euo pipefail

REPO="popsicle-lab/popsicle"
PREFIX="${HOME}/.local/bin"
VERSION="latest"
MODE="release"
WITH_INTENT=1
WITH_POPSICLE=1
ARCHIVE=""

say() { printf '[popsicle] %s\n' "$*"; }
die() { printf '[popsicle] error: %s\n' "$*" >&2; exit 1; }

while [[ $# -gt 0 ]]; do
  case "$1" in
    --version) VERSION="${2:?--version needs a tag}"; shift 2 ;;
    --prefix) PREFIX="${2:?--prefix needs a directory}"; shift 2 ;;
    --from-source) MODE="source"; shift ;;
    --archive) MODE="archive"; ARCHIVE="${2:?--archive needs a file}"; shift 2 ;;
    --intent-only) WITH_POPSICLE=0; shift ;;
    --no-intent) WITH_INTENT=0; shift ;;
    --uninstall) MODE="uninstall"; shift ;;
    -h|--help) sed -n '2,19p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) die "unknown option $1 (see --help)" ;;
  esac
done

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]:-$0}")" 2>/dev/null && pwd || true)"
REPO_ROOT=""
[[ -n "$SCRIPT_DIR" && -f "$SCRIPT_DIR/../crates/cli-ux/Cargo.toml" ]] && REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"

if [[ "$MODE" == "uninstall" ]]; then
  rm -f "$PREFIX/popsicle" "$PREFIX/intent"
  say "removed popsicle and intent from $PREFIX"
  exit 0
fi

fetch() { # url dest
  if command -v curl >/dev/null 2>&1; then curl -fsSL --retry 3 -o "$2" "$1" || die "download failed: $1"
  elif command -v wget >/dev/null 2>&1; then wget -q -O "$2" "$1" || die "download failed: $1"
  else die "need curl or wget"; fi
}

verify() { # file sha256-file
  local want got
  want="$(awk '{print $1; exit}' "$2")"
  if command -v sha256sum >/dev/null 2>&1; then got="$(sha256sum "$1" | awk '{print $1}')"
  else got="$(shasum -a 256 "$1" | awk '{print $1}')"; fi
  [[ "$want" == "$got" ]] || die "sha256 mismatch for $(basename "$1"): expected $want, got $got"
}

OS="$(uname -s)"; ARCH="$(uname -m)"
case "$OS/$ARCH" in
  Darwin/arm64|Darwin/aarch64) TARGET="aarch64-apple-darwin"; INTENT_ASSET="intent-macos-aarch64" ;;
  Darwin/x86_64) TARGET="x86_64-apple-darwin"; INTENT_ASSET="intent-macos-x86_64" ;;
  Linux/x86_64) TARGET="x86_64-unknown-linux-gnu"; INTENT_ASSET="intent-linux-x86_64" ;;
  *) die "no release build for $OS/$ARCH; on Windows download popsicle-x86_64-pc-windows-msvc.zip from https://github.com/$REPO/releases" ;;
esac

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
mkdir -p "$PREFIX"

# ---- popsicle ---------------------------------------------------------------
if [[ $WITH_POPSICLE -eq 1 ]]; then
  case "$MODE" in
    source)
      [[ -n "$REPO_ROOT" ]] || die "--from-source must run from a popsicle checkout"
      command -v cargo >/dev/null 2>&1 || die "cargo not found (https://rustup.rs)"
      if command -v npm >/dev/null 2>&1; then
        say "building the web UI"
        (cd "$REPO_ROOT/ui" && npm ci --silent && npm run build --silent)
      else
        say "npm not found: building without the web UI"
      fi
      (cd "$REPO_ROOT" && cargo build --release -p cli-ux)
      install -m 0755 "$REPO_ROOT/target/release/popsicle" "$PREFIX/popsicle"
      ;;
    archive)
      [[ -f "$ARCHIVE" ]] || die "no such archive: $ARCHIVE"
      tar -xzf "$ARCHIVE" -C "$TMP"
      install -m 0755 "$TMP/popsicle" "$PREFIX/popsicle"
      ;;
    release)
      base="https://github.com/$REPO/releases/latest/download"
      [[ "$VERSION" != "latest" ]] && base="https://github.com/$REPO/releases/download/$VERSION"
      say "downloading popsicle ($VERSION, $TARGET)"
      fetch "$base/popsicle-$TARGET.tar.gz" "$TMP/popsicle.tar.gz"
      fetch "$base/popsicle-$TARGET.tar.gz.sha256" "$TMP/popsicle.sha256"
      verify "$TMP/popsicle.tar.gz" "$TMP/popsicle.sha256"
      tar -xzf "$TMP/popsicle.tar.gz" -C "$TMP"
      install -m 0755 "$TMP/popsicle" "$PREFIX/popsicle"
      ;;
  esac
  say "installed $("$PREFIX/popsicle" --version 2>/dev/null | awk '/version/ {print "popsicle " $2}') to $PREFIX/popsicle"
fi

# ---- intent -----------------------------------------------------------------
if [[ $WITH_INTENT -eq 1 ]]; then
  PIN="$TMP/intent-lang-pin.toml"
  if [[ -n "$REPO_ROOT" && -f "$REPO_ROOT/packaging/intent-lang-pin.toml" ]]; then
    cp "$REPO_ROOT/packaging/intent-lang-pin.toml" "$PIN"
  else
    ref="main"; [[ "$VERSION" != "latest" ]] && ref="$VERSION"
    fetch "https://raw.githubusercontent.com/$REPO/$ref/packaging/intent-lang-pin.toml" "$PIN"
  fi
  pin() { awk -F'"' -v k="$1" '$1 ~ "^"k"[ ]*=" {print $2; exit}' "$PIN"; }
  INTENT_REPO="$(pin repo)"; INTENT_VERSION="$(pin version)"
  [[ -n "$INTENT_REPO" && -n "$INTENT_VERSION" ]] || die "cannot read packaging/intent-lang-pin.toml"
  say "downloading intent $INTENT_VERSION ($INTENT_ASSET)"
  fetch "$INTENT_REPO/releases/download/$INTENT_VERSION/$INTENT_ASSET" "$TMP/intent"
  fetch "$INTENT_REPO/releases/download/$INTENT_VERSION/$INTENT_ASSET.sha256" "$TMP/intent.sha256"
  verify "$TMP/intent" "$TMP/intent.sha256"
  install -m 0755 "$TMP/intent" "$PREFIX/intent"
  say "installed $("$PREFIX/intent" --version 2>/dev/null || echo "intent $INTENT_VERSION") to $PREFIX/intent"
fi

# ---- PATH -------------------------------------------------------------------
case ":$PATH:" in
  *":$PREFIX:"*) ;;
  *)
    rc="$HOME/.profile"; [[ "${SHELL:-}" == */zsh ]] && rc="$HOME/.zshrc"; [[ "${SHELL:-}" == */bash ]] && rc="$HOME/.bashrc"
    say "$PREFIX is not on PATH; add it with:"
    printf '    echo '\''export PATH="%s:$PATH"'\'' >> %s && source %s\n' "$PREFIX" "$rc" "$rc"
    ;;
esac
if [[ $WITH_POPSICLE -eq 1 ]]; then say "next: popsicle doctor --format json, then popsicle init in your repository"; fi
