#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../../../.."

test -f ui/src/components/ProductHealthPanel.tsx
test -f ui/src/components/MarkdownWithMermaid.tsx
grep -q 'workflow_profile' ui/src/pages/SettingsView.tsx
# Amended (PROJ-112): epic_task_id removed; issues link tasks via task_links.
grep -q 'getLinkedTaskIds' ui/src/lib/issueListUtils.ts
# Amended by PDR-009 (PROJ-117): by-task grouping (issueGroup.ts) removed.

cd ui && npm run build --silent

echo "golden-005 ok (workflow UI components + production build)"
