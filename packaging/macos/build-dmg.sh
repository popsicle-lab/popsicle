#!/usr/bin/env bash
# Build the popsicle CLI (web UI embedded) + intent + Install CLI.command into a DMG (macOS).
# When APPLE_SIGNING_IDENTITY is set, signs staging artifacts and notarizes the DMG
# if Apple notarization credentials are also present.
set -euo pipefail

if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "build-dmg.sh requires macOS" >&2
  exit 1
fi

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$ROOT"

TARGET="${CARGO_BUILD_TARGET:-}"

if [[ -f "$HOME/Library/Keychains/build.keychain-db" ]]; then
  # shellcheck source=/dev/null
  source "$(dirname "$0")/activate-signing-keychain.sh"
fi

echo "==> npm build (ui/) — embedded into the CLI as the web UI (ADR-038)"
(cd ui && npm ci && npm run build)

echo "==> cargo build --release -p cli-ux"
if [[ -n "$TARGET" ]]; then
  cargo build --release -p cli-ux --target "$TARGET"
  CLI="$ROOT/target/$TARGET/release/popsicle"
else
  cargo build --release -p cli-ux
  CLI="$ROOT/target/release/popsicle"
fi

if [[ ! -x "$CLI" ]]; then
  echo "missing CLI binary: $CLI" >&2
  exit 1
fi

STAGING="$(mktemp -d /tmp/popsicle-dmg-staging.XXXXXX)"
trap 'rm -rf "$STAGING"' EXIT
cp "$CLI" "$STAGING/popsicle"
chmod +x "$STAGING/popsicle"

echo "==> fetch intent-lang (packaging/intent-lang-pin.toml)"
INTENT_FETCH_OUT_DIR="$(mktemp -d /tmp/popsicle-intent-staging.XXXXXX)"
export INTENT_FETCH_OUT_DIR
if INTENT_BIN="$(bash packaging/macos/fetch-intent.sh)"; then
  cp "$INTENT_BIN" "$STAGING/intent"
  chmod +x "$STAGING/intent"
  INTENT_VER="$("$STAGING/intent" --version 2>/dev/null || true)"
  echo "==> bundled intent-lang ${INTENT_VER:-unknown}"
else
  fetch_status=$?
  if [[ $fetch_status -eq 2 ]]; then
    echo "==> intent-lang not bundled (fetch skipped or no asset for arch)" >&2
  else
    exit "$fetch_status"
  fi
fi
rm -rf "$INTENT_FETCH_OUT_DIR"

cp "packaging/macos/Install CLI.command" "$STAGING/Install CLI.command"
chmod +x "$STAGING/Install CLI.command"

VERSION="$(awk -F'"' '/^version = / {print $2; exit}' crates/cli-ux/Cargo.toml)"
ARCH="${POPSICLE_DMG_ARCH:-$(uname -m)}"
OUT_DIR="${POPSICLE_DMG_OUT_DIR:-$ROOT/target/release/bundle/dmg}"
OUT="$OUT_DIR/Popsicle_${VERSION}_${ARCH}.dmg"
mkdir -p "$OUT_DIR"
rm -f "$OUT"

sign_staging_if_configured() {
  local identity="${APPLE_SIGNING_IDENTITY:-}"
  [[ -n "$identity" ]] || return 0

  echo "==> signing DMG staging artifacts"
  codesign --force --options runtime --sign "$identity" "$STAGING/popsicle"
  if [[ -x "$STAGING/intent" ]]; then
    codesign --force --options runtime --sign "$identity" "$STAGING/intent"
  fi
}

notarize_dmg_if_configured() {
  local dmg="$1"
  if [[ -n "${APPLE_API_KEY:-}" && -n "${APPLE_API_ISSUER:-}" && -f "${APPLE_API_KEY_PATH:-}" ]]; then
    echo "==> notarizing DMG (App Store Connect API key)"
    xcrun notarytool submit "$dmg" \
      --key "$APPLE_API_KEY_PATH" \
      --key-id "$APPLE_API_KEY" \
      --issuer "$APPLE_API_ISSUER" \
      --wait
  elif [[ -n "${APPLE_ID:-}" && -n "${APPLE_PASSWORD:-}" && -n "${APPLE_TEAM_ID:-}" ]]; then
    echo "==> notarizing DMG (Apple ID)"
    xcrun notarytool submit "$dmg" \
      --apple-id "$APPLE_ID" \
      --team-id "$APPLE_TEAM_ID" \
      --password "$APPLE_PASSWORD" \
      --wait
  else
    echo "==> skipping DMG notarization (no Apple notarization credentials)"
    return 0
  fi
  xcrun stapler staple "$dmg"
  xcrun stapler validate "$dmg"
}

sign_staging_if_configured

echo "==> creating DMG: $OUT"
hdiutil create -volname "Popsicle" -srcfolder "$STAGING" -ov -format UDZO "$OUT" >/dev/null

notarize_dmg_if_configured "$OUT"

echo "DMG ready: $OUT"
ls -lh "$OUT"
if [[ -n "${APPLE_SIGNING_IDENTITY:-}" ]]; then
  spctl -a -vv "$OUT" 2>&1 || true
fi
echo ""
echo "Note: make build-dmg does NOT install into your shell PATH."
echo "  • Mount the DMG and run Install CLI.command, then \`popsicle ui\` opens the web UI"
echo "  • Or: make install-intent"
