Output of intent-lang, unedited: `acceptance-v1.json` from the protocol document of v0.5.0; the
others from commit 40a4c63 (after v0.5.0), which introduced version 2 of these artifacts.
`explore-*.json` and `replay-*.json` are of the emergency stop example (`examples/explore/estop`) at the
same commit: without and with a counterexample (`--without ApplyControl/newer`), then that one replayed
on the example's buggy and its correct implementation.
`origin/` is from commit 95001a9 (released as 0.7.0 with the same output), which says why a clause failed (`failure`): one
requirement, `Reserve`, with an implementation that is wrong in one way per file; `external.json` with tests written by
hand, `no-result.json` when nothing could be run. `pr22-*` are the red step of pull request 22 of this repository, as it
was and with its set-up corrected, each by v0.6.0 and by 95001a9. `replay-setup-failed.json` is a replay whose set-up broke (the orders example). Temporary paths in `no-result.json` are shortened.
