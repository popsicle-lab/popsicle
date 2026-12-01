#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../../../.."

bash -n "packaging/macos/Install CLI.command"
bash -n packaging/macos/build-dmg.sh

grep -q '.local/bin' "packaging/macos/Install CLI.command"
grep -q 'POPSICLE_HOME\|\.popsicle' "packaging/macos/Install CLI.command" || grep -q '.popsicle' "packaging/macos/Install CLI.command"

# Amended by ADR-038 (PROJ-109): the DMG ships only the CLI; no Popsicle.app.
! grep -q 'Popsicle.app' packaging/macos/build-dmg.sh

echo "golden-002 ok (macos install scripts; CLI-only DMG)"
