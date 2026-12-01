#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../../../.."

test -f intent-coder/guides/retro-doc-checklist.md
grep -q 'retro' intent-coder/guides/retro-doc-checklist.md
# Amended by PDR-009 (PROJ-117): the web UI retro banner was removed; the guide stays.

echo "golden-004 ok (retro-doc-checklist guide)"
