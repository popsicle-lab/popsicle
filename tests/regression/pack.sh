#!/usr/bin/env bash
# What the bundled pack promises by name: guides and skills that commands and AGENTS.md point to.
. "$(dirname "$0")/lib.sh"

has "the issue-author guide" "$("$BIN" guide skills/issue-author)" "Pipeline 决策树"
[ -f intent-coder/skills/issue-author/templates/issue-create-report.md ] || fail "issue-author has no template"
has "the checklist for later specs" "$(cat intent-coder/guides/retro-doc-checklist.md)" retro
weekly="$(cat intent-coder/pipelines/doc-sync-weekly.pipeline.yaml)"
has doc-sync-weekly "$weekly" health-sync living-doc-author
lacks doc-sync-weekly "$weekly" requires_approval
