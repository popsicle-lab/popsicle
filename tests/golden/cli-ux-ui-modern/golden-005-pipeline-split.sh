#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../../.."
# Amended by PDR-009 (PROJ-117): runs are a stage timeline with a document pane. ADR-052: looked for in the pages.
node ui/scripts/check-layout.mjs runs-and-products
echo "golden-005 ok (run timeline + products split layouts)"
