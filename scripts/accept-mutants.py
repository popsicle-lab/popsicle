#!/usr/bin/env python3
"""Does the acceptance notice a wrong implementation? (PDR-022 Decision 13)

Copies the repository, plants one mistake at a time and runs the acceptance
of the requirements it breaks. Each has to fail on the clause named here.

    scripts/accept-mutants.py [<name of one mistake>]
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

# name: (file, right, wrong, bindings, clause)
MUTANTS = {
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
    chosen = {k: v for k, v in MUTANTS.items() if len(sys.argv) < 2 or k == sys.argv[1]}
    if not chosen:
        print("one of:", *MUTANTS, sep="\n  ")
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
            elif clauses.get(clause) == "failed":
                print(f"caught    {name}: {clause}")
            else:
                failed = [c for c, s in clauses.items() if s == "failed"]
                print(f"MISSED    {name}: {clause} is {clauses.get(clause)}; failed: {failed}")
                missed += 1
    return 1 if missed else 0


if __name__ == "__main__":
    sys.exit(main())
