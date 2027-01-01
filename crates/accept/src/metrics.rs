//! `metrics.intent` on what is counted, compared and handed over.

use cli_ux::gate::CheckRecord;
use cli_ux::metrics::{self, Pack, RunFacts};
use cli_ux::problem::{self, Private};
use serde_json::json;

use crate::{served, some_of, Dir, Outcome, Rejected};

#[derive(Debug, Clone)]
pub struct Tally {
    pub executed: i64,
    pub reused: i64,
    pub not_run: i64,
    pub counted_runs: i64,
    pub counted_hits: i64,
}

#[derive(Debug, Clone)]
pub struct FirstPass {
    pub passed: i64,
    pub total: i64,
    pub known: bool,
    pub numerator: i64,
    pub denominator: i64,
}

#[derive(Debug, Clone)]
pub struct Retry {
    pub same_commit: bool,
    pub clean: bool,
    pub rework: bool,
    pub unstable: bool,
}

#[derive(Debug, Clone)]
pub struct Comparison {
    pub same_kind: bool,
    pub older_fixed: bool,
    pub newer_fixed: bool,
    pub older: i64,
    pub newer: i64,
    pub compared: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackSource {
    Fixed,
    Live,
    Unrecorded,
}

#[derive(Debug, Clone)]
pub struct RunPair {
    pub first: PackSource,
    pub second: PackSource,
    pub same_version: bool,
    pub same_digest: bool,
    pub together: bool,
}

fn pack(source: PackSource, version: &str, digest: &str) -> Pack {
    match source {
        PackSource::Fixed => Pack::Fixed {
            name: "p".into(),
            version: version.into(),
            digest: format!("{digest:0<64}"),
        },
        PackSource::Live => Pack::Live { name: "p".into() },
        PackSource::Unrecorded => Pack::Unrecorded,
    }
}

pub fn group(p: &mut RunPair) -> Outcome {
    let version = if p.same_version { "0.10.0" } else { "0.11.0" };
    let digest = if p.same_digest { "a1" } else { "b2" };
    let runs = [
        pack(p.first, "0.10.0", "a1"),
        pack(p.second, version, digest),
    ]
    .map(|pack| RunFacts {
        issue_type: "technical".into(),
        pipeline: "one".into(),
        completed_at: Some(9),
        pack,
        ..run(vec![record(1, "passed")])
    });
    let kinds = metrics::packs(&runs);
    let groups = kinds[0]["versions"].as_array().expect("versions");
    let counted: u64 = groups.iter().filter_map(|g| g["runs"].as_u64()).sum();
    served(counted == 2, format!("a run is left out: {groups:?}"))?;
    p.together = groups.len() == 1;
    Ok(())
}

#[derive(Debug, Clone)]
pub struct Problem {
    pub secrets: i64,
    pub personal: i64,
    pub leaked: i64,
    pub written: bool,
    pub sent: bool,
}

/// More of anything than this is refused by nobody and shows nothing new.
const MANY: u32 = 40;

fn few(n: i64) -> Result<u32, Rejected> {
    u32::try_from(n).ok().filter(|n| *n <= MANY).ok_or(Rejected)
}

/// The `n`th record of a run, each of a check of its own.
fn record(n: u32, status: &str) -> CheckRecord {
    serde_json::from_value(json!({
        "stage": "s", "check": format!("c{n}"), "status": status,
        "started_at": 100 + n, "finished_at": 110 + n, "commit": "a", "detail": "",
    }))
    .expect("record")
}

fn run(checks: Vec<CheckRecord>) -> RunFacts {
    RunFacts {
        run_id: "R1".into(),
        completed_at: Some(200),
        checks,
        ..Default::default()
    }
}

pub fn tally(t: &mut Tally) -> Outcome {
    let (executed, reused, not_run) = (few(t.executed)?, few(t.reused)?, few(t.not_run)?);
    let mut checks = Vec::new();
    for n in 0..executed {
        checks.push(record(n, if n % 2 == 0 { "passed" } else { "failed" }));
    }
    for n in 0..reused {
        let mut r = record(100 + n, "passed");
        r.reused_from = serde_json::from_value(json!([{
            "run_id": "R0", "stage": "s", "started_at": 1, "finished_at": 2,
        }]))
        .expect("source");
        checks.push(r);
    }
    for n in 0..not_run {
        checks.push(record(
            200 + n,
            if n % 2 == 0 { "skipped" } else { "unbound" },
        ));
    }
    let counted = metrics::tally(&[run(checks)]);
    t.counted_runs = i64::from(counted.executions);
    t.counted_hits = i64::from(counted.reused);
    Ok(())
}

pub fn first_pass(f: &mut FirstPass) -> Outcome {
    let total = few(f.total)?;
    let passed = some_of(f.passed, f.total)?;
    let mut checks = Vec::new();
    for n in 0..total {
        if n < passed {
            checks.push(record(n, "passed"));
        } else {
            // It passes in the end, which does not make it a first pass.
            checks.push(record(n, "failed"));
            let mut later = record(n, "passed");
            later.started_at += 50;
            later.finished_at += 50;
            checks.push(later);
        }
    }
    let rate = metrics::first_pass(&[run(checks)]);
    f.known = rate.value().is_some();
    f.numerator = i64::from(rate.numerator);
    f.denominator = i64::from(rate.denominator);
    Ok(())
}

pub fn retry(r: &mut Retry) -> Outcome {
    let failed = record(1, "failed");
    let mut passed = record(1, "passed");
    passed.started_at += 50;
    passed.finished_at += 50;
    passed.dirty = !r.clean;
    if !r.same_commit {
        passed.commit = Some("b".into());
    }
    let found = metrics::retries(&[run(vec![failed, passed])]);
    r.rework = found.rework == 1;
    r.unstable = found.unstable == 1;
    Ok(())
}

pub fn compare(c: &mut Comparison) -> Outcome {
    let (older, newer) = (few(c.older)?, few(c.newer)?);
    // What is not fixed is so in either way.
    for loose in [PackSource::Live, PackSource::Unrecorded] {
        let runs = |n: u32, fixed: bool, digest: &str, pipeline: &str| -> Vec<RunFacts> {
            let source = if fixed { PackSource::Fixed } else { loose };
            (0..n)
                .map(|i| RunFacts {
                    run_id: format!("{digest}-{i}"),
                    issue_type: "technical".into(),
                    pipeline: pipeline.into(),
                    pack: pack(source, "0.10.0", digest),
                    ..run(vec![record(i, "passed")])
                })
                .collect()
        };
        let other = if c.same_kind { "one" } else { "two" };
        let older = runs(older, c.older_fixed, "a1", "one");
        let newer = runs(newer, c.newer_fixed, "b2", other);
        metrics::compare(&older, &newer).map_err(|_| Rejected)?;
    }
    c.compared = true;
    Ok(())
}

pub fn prepare(p: &mut Problem) -> Outcome {
    let (secrets, personal) = (few(p.secrets)?, few(p.personal)?);
    let secret = |n: u32| match n % 4 {
        0 => format!("ghp_{n:036}"),
        1 => format!("s3cr3t-value-{n}"),
        2 => format!("pw{n}pw"),
        _ => format!("AKIA{n:016}"),
    };
    let person = |n: u32| match n % 3 {
        0 => "/Users/somebody/work".to_string(),
        1 => format!("some.body{n}@corp.example"),
        _ => "somebodys-laptop".to_string(),
    };
    let mut log = String::from("the check failed\n");
    for n in 0..secrets {
        let line = match n % 4 {
            1 => format!("DEPLOY_TOKEN={}\n", secret(n)),
            2 => format!("fetching https://bot:{}@host.example/x\n", secret(n)),
            _ => format!("using {} now\n", secret(n)),
        };
        log.push_str(&line);
    }
    for n in 0..personal {
        log.push_str(&format!("at {}: no such file\n", person(n)));
    }
    let private = Private {
        values: vec![
            ("/Users/somebody".into(), "<home>".into()),
            ("somebodys-laptop".into(), "<host>".into()),
        ],
    };
    let dir = Dir::new("problem");
    let out = dir.0.join("out");
    problem::write(&private, &[("log.txt", log)], &out)?;
    let written = std::fs::read_to_string(out.join("log.txt")).expect("written");
    let left = |text: &String| written.contains(text.as_str());
    let leaked = (0..secrets).map(secret).filter(left).count()
        + (0..personal).map(person).filter(left).count();
    p.leaked = leaked as i64;
    // With what it is about.
    p.written = written.contains("the check failed");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{claim, claim_eq};

    #[test]
    fn reused_and_skipped_checks_are_no_executions() {
        let mut t = Tally {
            executed: 3,
            reused: 2,
            not_run: 4,
            counted_runs: 0,
            counted_hits: 0,
        };
        tally(&mut t).expect("counted");
        claim_eq!((t.counted_runs, t.counted_hits), (3, 2));
    }

    #[test]
    fn a_later_pass_is_no_first_pass_and_nothing_has_no_rate() {
        for (passed, total, known) in [(3, 5, true), (0, 2, true), (0, 0, false)] {
            let mut f = FirstPass {
                passed,
                total,
                known: !known,
                numerator: 9,
                denominator: 9,
            };
            first_pass(&mut f).expect("rated");
            claim_eq!(
                (f.numerator, f.denominator, f.known),
                (passed, total, known)
            );
        }
    }

    #[test]
    fn the_same_commit_is_unstable_and_another_is_rework() {
        for (same_commit, clean) in [(true, true), (false, true), (true, false), (false, false)] {
            let mut r = Retry {
                same_commit,
                clean,
                rework: false,
                unstable: false,
            };
            retry(&mut r).expect("told apart");
            claim_eq!(r.rework, clean && !same_commit, "{r:?}");
            claim_eq!(r.unstable, clean && same_commit, "{r:?}");
        }
    }

    #[test]
    fn four_runs_or_other_work_or_no_fixed_content_are_not_compared() {
        for (older, newer, same_kind, older_fixed, newer_fixed, compared) in [
            (5, 5, true, true, true, true),
            (4, 9, true, true, true, false),
            (9, 4, true, true, true, false),
            (6, 6, false, true, true, false),
            (6, 6, true, false, true, false),
            (6, 6, true, true, false, false),
            (6, 6, true, false, false, false),
        ] {
            let mut c = Comparison {
                same_kind,
                older_fixed,
                newer_fixed,
                older,
                newer,
                compared: false,
            };
            claim_eq!(compare(&mut c).is_ok(), compared, "{c:?}");
        }
    }

    /// Two contents under one version of a pack, as `intent-coder@0.10.0` has
    /// them here; the repository's own; runs from before there were locks.
    #[test]
    fn a_group_is_one_content_and_never_a_mixture() {
        use PackSource::{Fixed, Live, Unrecorded};
        for (first, second, same_version, same_digest, together) in [
            (Fixed, Fixed, true, true, true),
            (Fixed, Fixed, true, false, false),
            (Fixed, Fixed, false, false, false),
            (Fixed, Live, true, true, false),
            (Unrecorded, Fixed, true, true, false),
            (Live, Unrecorded, true, true, false),
            (Live, Live, true, true, true),
            (Unrecorded, Unrecorded, true, true, true),
        ] {
            let mut p = RunPair {
                first,
                second,
                same_version,
                same_digest,
                together: !together,
            };
            group(&mut p).expect("grouped");
            claim_eq!(p.together, together, "{p:?}");
        }
    }

    #[test]
    fn no_kind_of_secret_or_name_is_left() {
        let mut p = Problem {
            secrets: 8,
            personal: 6,
            leaked: 9,
            written: false,
            sent: false,
        };
        prepare(&mut p).expect("written");
        claim!(p.leaked == 0 && p.written && !p.sent, "{p:?}");
    }
}
