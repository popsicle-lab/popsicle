#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../../../.."
# Amended by PDR-009 (PROJ-117): issues are a list with a side peek.
grep -q 'issues-layout-peek' ui/src/pages/Issues.tsx
grep -q 'IssuePeek' ui/src/pages/Issues.tsx
echo "golden-004 ok (issues list + peek)"
