#!/usr/bin/env python3
"""Does the acceptance notice a wrong implementation? (PDR-022 Decision 13)

Copies the repository, plants one mistake at a time and runs the acceptance
of the requirements it breaks. Each has to fail on the clause named here. A
test that breaks in its set-up has to be told from that; it takes intent
0.7.0 or later, which says why a test failed.

    scripts/accept-mutants.py [<name of a mistake, or of a binding>...]
"""

import json
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CLI, STORAGE = "crates/cli-ux/src", "crates/storage/src"

# A mistake in the set-up of a test: nothing is shown about the requirement,
# so the clause must not pass for violated (PDR-033). Pull request 22 had one.
# name: (file, right, wrong, bindings, clause)
BROKEN_TESTS = {
    "the set-up writes no pipeline": (
        "crates/accept/src/topic.rs",
        '            "name: one\\ndescription: d\\nstages:',
        '            "description: d\\nstages:',
        "topic", "StartIssue/started",
    ),
    "the set-up of a test by hand breaks": (
        "crates/accept/src/quality.rs",
        "            claim!(read_failure(&mut c).is_ok(), \"{c:?}\");",
        "            panic!(\"no database\");",
        "quality", "ReadClauseFailure/unexplained",
    ),
}

# name: (file, right, wrong, bindings, clause)
MUTANTS = {
    "another machine behind an alias is taken for the one confirmed": (
        f"{CLI}/ssh_view.rs",
        "        if who == machine.identity {",
        "        if who == machine.identity || !who.host.is_empty() {",
        "ssh-view", "LookAtSshMachine/kept",
    ),
    "a machine out of sight is shown as current": (
        f"{CLI}/ssh_view.rs",
        '"current": problem.is_none() && ',
        '"current": ',
        "ssh-view", "LookAtSshMachine/outdated",
    ),
    "jobs of other projects are given away": (
        f"{CLI}/snapshot.rs",
        "        .partition(|j| mine(&j.work.workspace_id));",
        "        .partition(|j| mine(&j.work.workspace_id) || j.state == JobState::Running);",
        "ssh-view", "ShareJobs/mine_only",
    ),
    "a job that is hidden is not counted": (
        f"{CLI}/snapshot.rs",
        "            *count = count.saturating_add(1);",
        "            *count = count.saturating_add(0);",
        "ssh-view", "ShowKeptJobs/moved",
    ),
    "a hidden job is named by the one that waits for it": (
        f"{CLI}/snapshot.rs",
        "            .filter(|name| !name.trim().is_empty())",
        "            .filter(|name| name.trim().is_empty())",
        "ssh-view", "ShowKeptJobs/details",
    ),
    "a second alias of one machine is a second machine": (
        f"{STORAGE}/ssh_machines.rs",
        "host       TEXT NOT NULL UNIQUE,",
        "host       TEXT NOT NULL,",
        "ssh-view", "AddSshMachine/one_entry",
    ),
    "the check that ran last hides the replays of the others": (
        f"{CLI}/traces.rs",
        '&["file", "binding", "without", "check"]',
        '&["file", "binding", "without"]',
        "coordination", "ListReplays/each_check",
    ),
    "two contents under one version are one group": (
        f"{CLI}/metrics.rs",
        "        (Pack::Live { .. }, Pack::Live { .. }) => true,",
        "        (Pack::Live { .. }, Pack::Live { .. }) => true,\n        (Pack::Fixed { version: a, .. }, Pack::Fixed { version: b, .. }) => a == b,",
        "metrics", "GroupRunsByPack/by_content",
    ),
    "the repository's own pack is compared": (
        f"{CLI}/metrics.rs",
        "packs.len() == 1 && packs.iter().all(|p| matches!(p, Pack::Fixed { .. }))",
        "packs.len() == 1",
        "metrics", "ComparePacks/fixed",
    ),
    "promises of no capability stay where they are written": (
        f"{CLI}/product_map.rs",
        "        groups.sort_by_key(|g| g.name.is_none());",
        "",
        "map", "ListCapabilities/ordered",
    ),
    "a rule of another file lends its implementation": (
        f"{CLI}/product_map.rs",
        "out.entry((file.clone(), rule.clone()))",
        "out.entry((\"products/shop/intents/orders.intent\".to_string(), rule.clone()))",
        "map", "NameImplementation/named",
    ),
    "a test that broke counts as a violation": (
        f"{CLI}/intent_artifacts.rs",
        'matches!(gap, Some("errored" | "not-run" | "unattributed"))',
        "false",
        "quality", "ReadClauseFailure/broken",
    ),
    "a failure without a reason counts as a violation": (
        f"{CLI}/intent_artifacts.rs",
        "                _ => Self::Failed,",
        "                _ => Self::Violated,",
        "quality", "ReadClauseFailure/unexplained",
    ),
    "broken tests prove red": (
        f"{CLI}/quality.rs",
        "        violated: in_state(ClauseState::Violated),",
        "        violated: [in_state(ClauseState::Violated), in_state(ClauseState::Broken)].concat(),",
        "quality", "ProveRed/shown",
    ),
    "closed issues are taken for a finished topic": (
        f"{CLI}/next.rs",
        "        match look_at_topic(store, t)? {",
        "        match look_at_topic(store, t)?.filter(|_| false) {",
        "topic", "AnswerNothingLeft/nothing",
    ),
    "an acceptance of an older commit lets a topic go on": (
        f"{CLI}/delivery.rs",
        "Joint::Before { .. } | Joint::Failed { .. } => return Phase::Reverifying,",
        "Joint::Before { .. } | Joint::Failed { .. } => {}",
        "coordination", "PlaceDelivery/example[0]",
    ),
    "GitHub was not asked, so there is no pull request": (
        f"{CLI}/delivery.rs",
        "        if seen.pull.is_none() {",
        "        if false {",
        "coordination", "PlaceDelivery/not_asked",
    ),
    "a pass of an older commit is shown as holding": (
        f"{CLI}/product_map.rs",
        "        ClauseState::Passed if applies => Shown::Holds,",
        "        ClauseState::Passed if applies || !applies => Shown::Holds,",
        "map", "ShowClause/held_before",
    ),
    "evidence found with other tools applies": (
        f"{CLI}/check_reuse.rs",
        "            Ok(Some(true)) => {}",
        "            Ok(Some(true | false)) => {}",
        "map", "JudgeEvidence/all",
    ),
    "an issue joins two open topics": (
        f"{CLI}/topics.rs",
        "open_of(all, issue).filter(|t| t.id != id)",
        "open_of(all, issue).filter(|_| false)",
        "topic", "JoinTopic/free",
    ),
    "a closed topic takes more issues": (
        f"{CLI}/topics.rs",
        "    if topic.closed {",
        "    if false {",
        "topic", "JoinTopic/topic_open",
    ),
    "an issue under way elsewhere joins": (
        f"{CLI}/topics.rs",
        "            if crate::workspace::active_run(tx, issue)?.is_some() {",
        "            if false {",
        "topic", "JoinTopic/not_started",
    ),
    "a member gets a worktree of its own": (
        f"{CLI}/topics.rs",
        "    if worktree.is_some() {",
        "    if false {",
        "topic", "StartInTopic/shared",
    ),
    "an issue that joins is not counted": (
        f"{CLI}/topics.rs",
        "            topic.members.push(Member {",
        "            topic.members.clone().push(Member {",
        "topic", "JoinTopic/counted",
    ),
    "a topic keeps only its first member": (
        f"{STORAGE}/sqlite.rs",
        "        for (n, m) in t.members.iter().enumerate() {",
        "        for (n, m) in t.members.iter().enumerate().take(1) {",
        "topic", "VerifyTopic/complete",
    ),
    "an old answer of the host is used": (
        f"{STORAGE}/remote/held.rs",
        "let file = self.of(version).join",
        "let file = self.of(version.min(7)).join",
        "team", "ServeHeldAnswer/current",
    ),
    "merging takes one side": (
        f"{CLI}/merge.rs",
        "for (n, _) in theirs.iter().chain(only_mine) {",
        "for (n, _) in theirs.iter().chain(only_mine.take(0)) {",
        "team", "MergeSharedRecord/mine",
    ),
    "a clash is settled by guessing": (
        f"{CLI}/merge.rs",
        "        _ => Err(at.to_string()),",
        "        _ => Ok(theirs.cloned()),",
        "team", "MergeSharedRecord/disjoint",
    ),
    "documents are merged as well": (
        f"{CLI}/merge.rs",
        "    if !is_record(path) {",
        "    if false {",
        "team", "MergeSharedRecord/structured",
    ),
    "a run of another machine is offered": (
        f"{CLI}/next.rs",
        ".filter(|p| !Path::new(p).is_dir())",
        ".filter(|_| false)",
        "team", "OfferRunHere/here",
    ),
    "a pack a run is locked to is removed": (
        f"{CLI}/cache.rs",
        "                (Some(of), _) => Some(of.join(\", \")),",
        "                (Some(_), _) => None,",
        "team", "CleanStored/idle",
    ),
    "a workspace with documents counts as empty": (
        f"{CLI}/cache.rs",
        "                .all(|d| size(&self.dir.join(d)) == 0 && entries(&self.dir.join(d)).is_empty())",
        "                .all(|_| true)",
        "team", "CleanStored/regenerable",
    ),
    "an edit on both machines is overwritten": (
        f"{CLI}/team.rs",
        "    if local_sha.is_none() || local_sha.as_ref() == base.map(|b| &b.sha256) {",
        "    if true {",
        "collaboration", "CollabI18SyncNeverOverwritesUnsyncedEdits/kept",
    ),
    "a failed transaction is committed": (
        f"{STORAGE}/remote/client.rs",
        'format!("/tx/{}/rollback", begun.tx)',
        'format!("/tx/{}/commit", begun.tx)',
        "collaboration", "CollabI14RemoteWriteIsAtomic/rolled_back",
    ),
    "a host of another release is used": (
        f"{STORAGE}/remote/client.rs",
        "if info.schema_version != mine {",
        "if false {",
        "collaboration", "CollabI17SchemaVersionMustMatch/same_schema",
    ),
    "slots are handed out twice": (
        f"{STORAGE}/resources.rs",
        "} else if cost > machine.free_slots() {",
        "} else if false {",
        "machine", "ReserveMachine/fits",
    ),
    "a machine that is offline gets work": (
        f"{STORAGE}/machines.rs",
        "(!machine.is_online(now)).then_some(Refusal::Offline)",
        "false.then_some(Refusal::Offline)",
        "machine", "OfferMachineToProject/online",
    ),
    "altered evidence still counts": (
        f"{CLI}/check_reuse.rs",
        "if sha256_file(&path)? != e.sha256 {",
        "if false {",
        "reuse", "ReuseCheckResultOnSameCommit/trusted_source",
    ),
    "a failure after the pass is overlooked": (
        f"{CLI}/check_reuse.rs",
        ".take_while(|(_, c)| !failed(c))",
        ".filter(|(_, c)| !failed(c))",
        "reuse", "ReuseCheckResultOnSameCommit/trusted_source",
    ),
    "an altered pack is used": (
        f"{CLI}/packs.rs",
        "    if digest_dir(&dir)? != lock.digest.as_deref().unwrap_or_default() {\n        return Err(problem(format!(\n            \"{} was changed",
        "    if false {\n        return Err(problem(format!(\n            \"{} was changed",
        "pack", "OpenLockedPack/intact",
    ),
    "a pack in use is removed": (
        f"{CLI}/packs.rs",
        "if !users.is_empty() {",
        "if false {",
        "pack", "RemovePack/unused",
    ),
    "a late report overwrites the result": (
        f"{STORAGE}/queue.rs",
        "WHERE id = ?1 AND outcome IS NULL",
        "WHERE id = ?1",
        "queue", "FinishAttempt/first_report",
    ),
    "a job proves another commit": (
        f"{STORAGE}/queue.rs",
        "AND commit_sha = ?5 AND fingerprint = ?6",
        "AND ?5 = ?5 AND fingerprint = ?6",
        "queue", "ProveWithJobResult/same_commit",
    ),
    "a running attempt is taken for dead": (
        f"{CLI}/queue.rs",
        "    if alive {\n        Fate::Alive",
        "    if false {\n        Fate::Alive",
        "queue", "ReconcileAttempt/gone",
    ),
    "a clause that stays red passes": (
        f"{CLI}/quality.rs",
        "state != Some(&ClauseState::Passed)",
        "state == Some(&ClauseState::Failed)",
        "quality", "ConfirmGreen/all_green",
    ),
    "a longer circle of dependencies is not seen": (
        f"{CLI}/topics.rs",
        "open.push([path.clone(), vec![next]].concat());",
        "let _ = next;",
        "topic", "AddDependency/acyclic",
    ),
    "an issue starts before its dependencies": (
        f"{CLI}/workspace.rs",
        "        let unmet = crate::topics::unmet(self, key)?;\n        if unmet.is_empty() {",
        "        let unmet = crate::topics::unmet(self, key)?;\n        if true {",
        "topic", "StartIssue/satisfied",
    ),
    "next offers what has to wait": (
        f"{CLI}/next.rs",
        "        if !unmet.is_empty() {",
        "        if false {",
        "topic", "OfferNext/satisfied",
    ),
    "two issues write in one directory": (
        f"{STORAGE}/worktrees.rs",
        "Some(h) if !may_replace(&h) => return Ok(Some(Err(h))),",
        "Some(h) if !may_replace(&h) => {}",
        "topic", "TakeDirectory/free",
    ),
    "the former holder still delivers": (
        f"{CLI}/workspace.rs",
        "        self.hold_directories(run_id)?;\n        let done = self.complete_stage_inner(",
        "        let done = self.complete_stage_inner(",
        "topic", "DeliverFromDirectory/current",
    ),
    "a topic is verified before all are ready": (
        f"{CLI}/topics.rs",
        "    if !missing.is_empty() {\n        return refuse(format!(\n            \"{id} cannot",
        "    if false {\n        return refuse(format!(\n            \"{id} cannot",
        "topic", "VerifyTopic/complete",
    ),
    "one failure does not hold the others back": (
        f"{CLI}/topics.rs",
        "out.passed = verified && failures.is_empty();",
        "out.passed = true;",
        "topic", "CompleteMember/all_hold",
    ),
    "an old joint result lets new work pass": (
        f"{CLI}/check_reuse.rs",
        "    if record.commit.is_none() || record.commit != head.commit {",
        "    if record.commit.is_none() {",
        "topic", "CompleteMember/same_commit",
    ),
    "no evidence looks like a pass": (
        f"{CLI}/product_map.rs",
        "return (Shown::NoEvidence, false);",
        "return (Shown::Holds, false);",
        "map", "ShowClause/none",
    ),
    "an old finding looks current": (
        f"{CLI}/check_reuse.rs",
        "    if record.commit.is_none() || record.commit != head.commit {",
        "    if record.commit.is_none() {",
        "map", "JudgeEvidence/all",
    ),
    "missing evidence is left out of the verdict": (
        f"{CLI}/product_map.rs",
        "n if of(Shown::Holds) == n => Some(Shown::Holds),",
        "_ if of(Shown::Holds) > 0 => Some(Shown::Holds),",
        "map", "SummarizeRules/unproven",
    ),
    "a rule without a promise is dropped": (
        f"{CLI}/product_map.rs",
        "            out.unclassified.push(id);",
        "            let _ = id;",
        "map", "PlaceRules/rest",
    ),
    "a refusal of old callers is not listed": (
        f"{CLI}/spec_changes.rs",
        'if matches!(&*pre_dir, "tighter" | "mixed") {',
        'if matches!(&*pre_dir, "mixed") {',
        "map", "GroupSpecChanges/refusing",
    ),
    "a fork testifies": (
        f"{CLI}/external.rs",
        "    if repository != host.repository() {",
        "    if false {",
        "external", "AcceptExternalResult/source",
    ),
    "a branch changes the workflow that judges it": (
        f"{CLI}/external.rs",
        "        } else if !unchanged {",
        "        } else if false {",
        "external", "AcceptExternalResult/workflow",
    ),
    "a result of another commit is used": (
        f"{CLI}/external.rs",
        "    if record.commit.as_deref() != Some(wanted.commit) {",
        "    if false {",
        "external", "AcceptExternalResult/commit",
    ),
    "a differently configured check is taken for the same": (
        f"{CLI}/external.rs",
        "    if record.fingerprint.as_deref() != Some(wanted.fingerprint) {",
        "    if false {",
        "external", "AcceptExternalResult/configuration",
    ),
    "an altered report of a workflow is used": (
        f"{CLI}/external.rs",
        "        if sha256_file(&dir.join(&file.path)).as_deref() != Some(&*file.sha256) {",
        "        if false {",
        "external", "AcceptExternalResult/intact",
    ),
    "a workflow is started without permission": (
        f"{CLI}/external.rs",
        "    if !source.dispatch {",
        "    if false {",
        "external", "DelegateCheck/allowed",
    ),
    "a workflow is started twice": (
        f"{CLI}/external.rs",
        "    if let Some(run) = running.iter().find(open) {",
        "    if let Some(run) = running.iter().find(open).filter(|_| false) {",
        "external", "DelegateCheck/idle",
    ),
    "the newest of several merges is blamed": (
        f"{CLI}/mainline.rs",
        "            if let [only] = &out.between[..] {",
        "            if let [only, ..] = &out.between[..] {",
        "external", "BlameMerge/single",
    ),
    "a merge is suggested before its dependencies": (
        f"{CLI}/mainline.rs",
        "    if !pr.waits_for.is_empty() {",
        "    if false {",
        "external", "SuggestMerge/dependencies",
    ),
    "a decision is changed after the fact": (
        f"{CLI}/decisions.rs",
        "        if d.standing == Standing::Decided {\n            return refuse",
        "        if false {\n            return refuse",
        "coordination", "AnswerDecision/open",
    ),
    "answering oneself is not marked": (
        f"{CLI}/decisions.rs",
        "        d.self_answered = session.is_some() && d.asked_by.as_deref() == session;",
        "        d.self_answered = false;",
        "coordination", "AnswerDecision/marked",
    ),
    "a shelved question holds nothing up": (
        f"{CLI}/decisions.rs",
        "d.blocking && d.standing != Standing::Decided &&",
        "d.blocking && d.standing == Standing::Asked && false &&",
        "coordination", "WorkOnIssue/decided",
    ),
    "an event is repeated": (
        f"{CLI}/events.rs",
        "        if ledger.holding.contains_key(&fact.id) {",
        "        if false {",
        "coordination", "ReportEvent/not_again",
    ),
    "authors approve their own work": (
        f"{CLI}/wrapup.rs",
        "        } else if pull.authors.contains(&r.by) {",
        "        } else if false {",
        "coordination", "CountReview/independent",
    ),
    "an approval of an older commit counts": (
        f"{CLI}/wrapup.rs",
        "        } else if r.commit != pull.head {",
        "        } else if false {",
        "coordination", "CountReview/current",
    ),
    "unpushed commits are overlooked": (
        f"{CLI}/wrapup.rs",
        '                n => Err(format!("{n} commit(s) are only here")),',
        '                n => Ok(format!("{n} commit(s) are only here")),',
        "coordination", "FinishDelivery/nothing_left",
    ),
    "a reproduced counterexample passes": (
        f"{CLI}/traces.rs",
        '                "not-reproduced" => continue,\n                "reproduced" =>',
        '                "not-reproduced" | "reproduced" => continue,\n                "never" =>',
        "coordination", "AcceptTraces/replay",
    ),
    "a search that did not finish passes": (
        f"{CLI}/traces.rs",
        '                "none-found" => continue,',
        '                "none-found" | "resource-exhausted" => continue,',
        "coordination", "AcceptTraces/search",
    ),
    "reused results count as executions": (
        f"{CLI}/metrics.rs",
        'c.reused_from.is_empty() && matches!',
        'matches!',
        "metrics", "TallyChecks/runs",
    ),
    "a pass in the end counts as a first pass": (
        f"{CLI}/metrics.rs",
        'u32::from(list[0].status == "passed")',
        'u32::from(list[list.len() - 1].status == "passed")',
        "metrics", "RateFirstPass/numerator",
    ),
    "nothing at all is a rate": (
        f"{CLI}/metrics.rs",
        "(self.denominator > 0).then(",
        "true.then(",
        "metrics", "RateFirstPass/known",
    ),
    "an unstable check is called rework": (
        f"{CLI}/metrics.rs",
        "} else if failed.commit == passed.commit {",
        "} else if false {",
        "metrics", "ClassifyRetry/unstable",
    ),
    "a handful of runs is compared": (
        f"{CLI}/metrics.rs",
        "    if before.len() < ENOUGH_RUNS || after.len() < ENOUGH_RUNS {",
        "    if before.is_empty() || after.is_empty() {",
        "metrics", "ComparePacks/enough",
    ),
    "different work is compared": (
        f"{CLI}/metrics.rs",
        "    if kinds.len() > 1 {",
        "    if false {",
        "metrics", "ComparePacks/similar",
    ),
    "named secrets stay in the material": (
        f"{CLI}/problem.rs",
        "        if !is_secret_name(name) {",
        "        if true {",
        "metrics", "PrepareProblem/clean",
    ),
    "a run from before an upgrade takes whatever stage is there": (
        f"{CLI}/workspace.rs",
        "        let known = pipeline.stages.iter().position(|s| s.name == row.name);",
        "        let known = pipeline.stages.iter().position(|_| true);",
        "pack", "ContinueOldRun/known",
    ),
}


def accept(tree: Path, only: str):
    """`{clause: status}`, or the log when the run could not be carried out."""
    reports = tree / "reports"
    env = {**os.environ, "CARGO_TARGET_DIR": str(ROOT / "target/mutants")}
    run = subprocess.run(
        ["scripts/accept.sh", str(reports), "--only", only],
        cwd=tree, env=env, capture_output=True, text=True,
    )
    report = reports / f"{only}.json"
    if run.returncode > 1 or not report.is_file():
        return None, run.stdout + run.stderr
    clauses = json.loads(report.read_text())["clauses"]
    report.unlink()
    return {c["id"]: c["status"] for c in clauses}, ""


def main() -> int:
    asked = sys.argv[1:]
    every = {**MUTANTS, **BROKEN_TESTS}
    chosen = {k: v for k, v in every.items() if not asked or k in asked or v[3] in asked}
    if not chosen:
        print("one of:", *every, sep="\n  ")
        return 2
    files = subprocess.run(
        ["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard"],
        cwd=ROOT, capture_output=True, text=True, check=True,
    ).stdout.split("\0")
    missed = 0
    with tempfile.TemporaryDirectory() as tmp:
        tree = Path(tmp)
        for name in filter(None, files):
            if (ROOT / name).is_file():
                (tree / name).parent.mkdir(parents=True, exist_ok=True)
                # With new times: the build cache may hold an earlier mistake.
                shutil.copyfile(ROOT / name, tree / name)
                shutil.copymode(ROOT / name, tree / name)
        for only in sorted({m[3] for m in chosen.values()}):
            clauses, log = accept(tree, only)
            if clauses is None or "failed" in clauses.values():
                print(f"{only}: does not pass without a mistake\n{log}")
                return 2
        for name, (file, right, wrong, only, clause) in chosen.items():
            path = tree / file
            text = path.read_text()
            if text.count(right) != 1:
                print(f"OUTDATED  {name}: `{right}` is not in {file} exactly once")
                missed += 1
                continue
            path.write_text(text.replace(right, wrong))
            clauses, log = accept(tree, only)
            path.write_text(text)
            os.utime(path)
            if clauses is None:
                print(f"BROKEN    {name}:\n{log[-2000:]}")
                missed += 1
            elif name in BROKEN_TESTS:
                if clauses.get(clause) in ("passed", "failed"):
                    print(f"MISSED    {name}: {clause} is {clauses.get(clause)}")
                    missed += 1
                else:
                    print(f"told      {name}: {clause} is {clauses.get(clause)}, not failed")
            elif clauses.get(clause) == "failed":
                print(f"caught    {name}: {clause}")
            else:
                failed = [c for c, s in clauses.items() if s == "failed"]
                print(f"MISSED    {name}: {clause} is {clauses.get(clause)}; failed: {failed}")
                missed += 1
    return 1 if missed else 0


if __name__ == "__main__":
    sys.exit(main())
