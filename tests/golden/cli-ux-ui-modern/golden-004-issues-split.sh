#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../../.."
# Amended by PDR-009 (PROJ-117): issues are a list with a side peek. ADR-052: looked for in the page.
node ui/scripts/check-layout.mjs issues
echo "golden-004 ok (issues list + peek)"
