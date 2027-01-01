#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../../.."

# The pages themselves, rendered with answers of the API: the health of a product (was ProductHealthPanel, now the tab
# of its tasks), diagrams in the text of a task, and the tasks of an issue (was getLinkedTaskIds). ADR-051.
node ui/scripts/check-workflow-ui.mjs

test -f ui/src/components/MarkdownWithMermaid.tsx
grep -q 'workflow_profile' ui/src/pages/SettingsView.tsx
# Amended by PDR-009 (PROJ-117): by-task grouping (issueGroup.ts) removed.

cd ui && npm run build --silent
# What the page shows is in what is served, too.
for field in has_architecture_md unresolved_intents task_links workflow_profile; do
  grep -rqF "$field" dist/assets || { echo "the built UI does not use $field" >&2; exit 1; }
done

echo "golden-005 ok (workflow UI pages + production build)"
