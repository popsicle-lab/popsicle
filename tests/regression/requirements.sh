#!/usr/bin/env bash
# Our own requirements on the real implementation, and planted mistakes that have to be noticed (PDR-022). Takes long.
. "$(dirname "$0")/lib.sh"

# popsicle reads requirements through intent-lang and parses none itself (PDR-024).
! grep -rnE 'strip_prefix\("(intent|safety) "\)' crates/cli-ux/src | grep -v intent_cli.rs || fail "a requirement is parsed here"
make -s accept
make -s accept-mutants
