#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../../../.."
# Amended by PDR-009 (PROJ-117): runs are a stage timeline with a document pane.
grep -q 'run-layout-split' ui/src/pages/RunDetail.tsx
grep -q 'explorer-split' ui/src/pages/ProductExplorerView.tsx
echo "golden-005 ok (run timeline + products split layouts)"
