//! `map.intent` on the product map and the groups of requirement changes.

use std::collections::BTreeMap;

use cli_ux::check_reuse::Judge;
use cli_ux::gate::{evaluate_stage_gates, GateContext};
use cli_ux::intent_artifacts::ClauseState;
use cli_ux::product_map::{self, Found, Shown};
use cli_ux::project_config::{load_project_config, AgentLanguage};
use cli_ux::reason::Reason;
use serde_json::{json, Value};
use skill_runtime::GateSpec;

use crate::artifacts::fixture;
use crate::{git, served, some_of, Dir, Outcome, Rejected};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Finding {
    Holding,
    Violating,
    Undecided,
}

#[derive(Debug, Clone)]
pub struct ClauseView {
    pub has_evidence: bool,
    pub found: Finding,
    pub applies: bool,
    pub shown: Shown,
    pub marked_current: bool,
}

#[derive(Debug, Clone)]
pub struct RuleGroup {
    pub clauses: i64,
    pub holding: i64,
    pub held_before: i64,
    pub violated: i64,
    pub no_evidence: i64,
    pub verdict: Shown,
}

#[derive(Debug, Clone)]
pub struct RuleList {
    pub readable: bool,
    pub rules: i64,
    pub promised: i64,
    pub under_promise: i64,
    pub unclassified: i64,
}

#[derive(Debug, Clone)]
pub struct ChangeList {
    pub refusing: i64,
    pub weaker: i64,
    pub stronger: i64,
    pub undetermined: i64,
    pub refusing_shown: i64,
    pub weaker_shown: i64,
    pub stronger_shown: i64,
    pub undetermined_shown: i64,
}

/// Every way a clause can end up in this finding has to look the same. A
/// report that has no evidence of it is none.
fn states(finding: Finding) -> &'static [ClauseState] {
    match finding {
        Finding::Holding => &[ClauseState::Passed],
        Finding::Violating => &[ClauseState::Violated, ClauseState::Failed],
        Finding::Undecided => &[
            ClauseState::Unexercised,
            ClauseState::Manual,
            ClauseState::Unknown,
            ClauseState::Broken,
            ClauseState::Blocked,
            ClauseState::Skipped,
        ],
    }
}

pub fn show_clause(c: &mut ClauseView) -> Outcome {
    // One reason is as good as another.
    let why = |code| Reason::new(code, json!({}), "");
    let mut seen = Vec::new();
    for state in states(c.found) {
        let found = |misfits| Found {
            state: *state,
            misfits,
        };
        if !c.has_evidence {
            seen.push(product_map::show(None));
        } else if c.applies {
            seen.push(product_map::show(Some(&found(vec![]))));
        } else {
            for code in ["other_commit", "changed_now", "environment_unknown"] {
                seen.push(product_map::show(Some(&found(vec![why(code)]))));
            }
        }
    }
    if !c.has_evidence {
        // A report that says so has none either.
        let none = Found {
            state: ClauseState::NoEvidence,
            misfits: Vec::new(),
        };
        seen.push((product_map::show(Some(&none)).0, seen[0].1));
    }
    (c.shown, c.marked_current) = seen[0];
    if seen.iter().any(|s| *s != seen[0]) {
        // At least one of them is wrong, and this operation refuses nothing:
        // a display that none of them has is the one that cannot be right.
        eprintln!("not shown the same way: {seen:?}");
        let all = [
            Shown::Violated,
            Shown::Holds,
            Shown::HeldBefore,
            Shown::Unproven,
        ];
        let other = all.into_iter().find(|d| seen.iter().all(|s| s.0 != *d));
        c.shown = other.expect("fewer ways than displays");
    }
    Ok(())
}

pub fn summarize(g: &mut RuleGroup) -> Outcome {
    let holding = some_of(g.holding, g.clauses)?;
    let before = some_of(g.held_before, g.clauses - g.holding)?;
    let violated = some_of(g.violated, g.clauses - g.holding - g.held_before)?;
    let none = some_of(
        g.no_evidence,
        g.clauses - g.holding - g.held_before - g.violated,
    )?;
    let counts = BTreeMap::from([
        (Shown::Holds, holding),
        (Shown::HeldBefore, before),
        (Shown::Violated, violated),
        (Shown::NoEvidence, none),
        (
            Shown::Unproven,
            u32::try_from(g.clauses)? - holding - before - violated - none,
        ),
    ]);
    g.verdict = product_map::summarize(&counts).ok_or(Rejected)?;
    Ok(())
}

#[derive(Debug, Clone)]
pub struct Evidence {
    pub same_commit: bool,
    pub clean_then: bool,
    pub clean_now: bool,
    pub same_config: bool,
    pub same_environment: bool,
    pub intact: bool,
    pub applies: bool,
}

/// A check really runs in a repository, which then changes as `e` says.
pub fn judge(e: &mut Evidence) -> Outcome {
    let dir = Dir::new("evidence");
    let (root, state) = (dir.0.join("repo"), dir.0.join("state"));
    std::fs::create_dir_all(root.join("products/shop")).expect("root");
    std::fs::create_dir_all(state.join("runs")).expect("runs");
    let tools = dir.0.join("tools");
    std::fs::write(&tools, "1").expect("tools");
    let configure = |command: &str| {
        let text = format!(
            "checks:\n  accept:\n    run: \"{command} > {{evidence_dir}}/r.json\"\n    evidence: \"{{evidence_dir}}/r.json\"\n    environment: cat {}\n",
            tools.display()
        );
        cli_ux::test_support::write_project_yaml(&root, &text);
        load_project_config(&root).expect("config").checks
    };
    let checks = configure("echo one");
    git(&root, &["init", "-q"]);
    // What is configured is not part of what was verified here.
    std::fs::write(root.join(".gitignore"), ".popsicle\n").expect("ignore");
    git(&root, &["add", "-A"]);
    git(&root, &["commit", "-q", "-m", "one"]);
    let change = root.join("left");
    if !e.clean_then {
        std::fs::write(&change, "x").expect("change");
    }
    let ctx = GateContext {
        root: &root,
        state_dir: &state,
        product: "shop",
        run_id: "R1",
        stage: "verify",
        base_sha: "",
        checks: &checks,
        machine: Some("here".into()),
        finished: Vec::new(),
        no_reuse: false,
    };
    let report = evaluate_stage_gates(&ctx, &[GateSpec::Check("accept".into())]).remove(0);
    let record = report.record.expect("record");
    assert_eq!(record.status, "passed", "{}", record.detail);
    if !e.clean_then {
        std::fs::remove_file(&change).expect("clean");
    }
    if !e.same_commit {
        git(&root, &["commit", "-q", "--allow-empty", "-m", "two"]);
    }
    if !e.clean_now {
        std::fs::write(&change, "x").expect("change");
    }
    if !e.same_config {
        configure("echo two");
    }
    if !e.same_environment {
        std::fs::write(&tools, "2").expect("tools");
    }
    if !e.intact {
        let file = &record.evidence.as_ref().expect("evidence").path;
        std::fs::write(root.join(file), "other").expect("altered");
    }
    e.applies = Judge::open(&root, &state).misfits("R1", &record).is_empty();
    Ok(())
}

pub fn place(l: &mut RuleList) -> Outcome {
    let (promised, rules) = (some_of(l.promised, l.rules)?, u32::try_from(l.rules)?);
    let name = |i: u32| format!("Rule{i}");
    // Two promises share what they claim, in part and in another file.
    let goal = |from: u32| json!({"name": format!("G{from}"), "realized_by": (from..promised).map(name).collect::<Vec<_>>()});
    let rule = |i| json!({"name": name(i), "clauses": [], "annotations": []});
    let artifact = json!({
        "kind": "intent.symbols",
        "schema_version": if l.readable { 1 } else { 99 },
        "tool": {"name": "intent", "version": "0.5.0"},
        "files": [
            {"file": "goals.intent", "goals": [goal(0), goal(1)], "intents": [], "safeties": []},
            {
                "file": "rules.intent",
                "goals": [],
                "intents": (0..rules).filter(|i| i % 3 != 2).map(rule).collect::<Vec<_>>(),
                "safeties": (0..rules).filter(|i| i % 3 == 2).map(rule).collect::<Vec<_>>(),
            },
        ],
    });
    let placed = product_map::place(&artifact)?;
    l.under_promise = placed.promised.len() as i64;
    l.unclassified = placed.unclassified.len() as i64;
    Ok(())
}

pub fn group(c: &mut ChangeList) -> Outcome {
    let mut artifact = fixture("impact.json");
    let all = artifact["diff"]["changes"].take();
    let sample = |is: &dyn Fn(&Value) -> bool| {
        let all = all.as_array().expect("changes");
        all.iter().find(|c| is(c)).cloned().expect("sample")
    };
    let mut changes = Vec::new();
    for (count, sample) in [
        (
            c.refusing,
            sample(&|c| c["precondition"]["direction"] == "tighter"),
        ),
        (c.weaker, sample(&|c| c["kind"] == "removed")),
        (c.stronger, sample(&|c| c["kind"] == "added")),
        (
            c.undetermined,
            sample(&|c| c["precondition"]["direction"] == "undetermined"),
        ),
    ] {
        changes.extend((0..u32::try_from(count)?).map(|i| {
            let mut change = sample.clone();
            change["name"] = format!("Rule{i}").into();
            change
        }));
    }
    artifact["diff"]["changes"] = changes.into();
    let groups = cli_ux::spec_changes::groups(&artifact, AgentLanguage::En);
    c.refusing_shown = groups.refuses.len() as i64;
    c.weaker_shown = groups.weaker.len() as i64;
    c.stronger_shown = groups.stronger.len() as i64;
    c.undetermined_shown = groups.undetermined.len() as i64;
    Ok(())
}

#[derive(Debug, Clone)]
pub struct SpecSearch {
    pub asked: bool,
    pub matching: i64,
    pub limit: i64,
    pub shown: i64,
    pub more: i64,
}

#[derive(Debug, Clone)]
pub struct SourceRef {
    pub records: i64,
    pub opened: i64,
}

/// A checkout with one product and these files in it.
fn checkout(files: &[(String, String)]) -> Dir {
    let dir = Dir::new("specs");
    std::fs::create_dir_all(dir.0.join("products/shop/tasks/daily-ops")).expect("product");
    for (path, body) in files {
        let path = dir.0.join(path);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("dir");
        std::fs::write(path, body).expect("write");
    }
    dir
}

fn decision(number: u32, slug: &str, title: &str) -> (String, String) {
    (
        format!("products/shop/decisions/pdr/PDR-{number:03}-{slug}.md"),
        format!("# PDR-{number:03} · {title}\n\n> **Status**: Accepted\n> **Date**: 2026-01-01\n"),
    )
}

pub fn find(s: &mut SpecSearch) -> Outcome {
    let (matching, limit) = (u32::try_from(s.matching)?, usize::try_from(s.limit)?);
    if limit == 0 {
        return Err(Rejected);
    }
    // Every other one is a task; two things are about something else.
    let task = |i: u32, title: &str| {
        (
            format!("products/shop/tasks/daily-ops/T-SH-{i:04}-x.md"),
            format!("---\ntask_id: T-SH-{i:04}\ntitle: \"{title}\"\njourney_stage: daily-ops\n---\n\nx\n"),
        )
    };
    let mut files: Vec<_> = (0..matching)
        .map(|i| match i % 2 {
            0 => decision(i, "x", "Cancel an order"),
            _ => task(i, "I cancel my order"),
        })
        .collect();
    files.push(decision(9000, "y", "Ship an order"));
    files.push(task(9001, "I pay"));
    let dir = checkout(&files);
    let query = if s.asked { "ORDER cancel" } else { "  " };
    let found = cli_ux::specs::find(&dir.0, query, limit)?;
    served(found.unread.is_empty(), format!("{:?}", found.unread))?;
    for hit in &found.hits {
        let fits = hit.name.to_lowercase().contains("cancel");
        served(fits, format!("{hit:?}"))?;
    }
    s.shown = found.hits.len() as i64;
    s.more = found.more as i64;
    Ok(())
}

pub fn open_source(r: &mut SourceRef) -> Outcome {
    let records = u32::try_from(r.records)?;
    let mut files: Vec<_> = (0..records)
        .map(|i| decision(7, &format!("v{i}"), &format!("Decision {i}")))
        .collect();
    // Begins the same, and is another one.
    files.push(decision(70, "z", "Another"));
    let dir = checkout(&files);
    let opened = cli_ux::specs::open_source(&dir.0, "shop", "PDR-007")?;
    let mut all = opened.iter();
    let right = all.all(|f| f.record.id == "PDR-007" && f.body.contains("Decision"));
    served(right, "another record")?;
    r.opened = opened.len() as i64;
    Ok(())
}

#[derive(Debug, Clone)]
pub struct CapabilityList {
    pub readable: bool,
    pub declared: i64,
    pub undeclared: i64,
    pub ungrouped: bool,
    pub listed: i64,
    pub in_order: bool,
}

const RULE: &str = "type Order {\n  paid: Bool\n}\n\nintent Pay(o: Order) {\n  modifies o.paid\n  ensure paid: o.paid' == true\n}\n";

/// A promise that `Pay` keeps, of this capability or of none.
fn promise(capability: Option<&str>, name: &str) -> String {
    let of = capability.map_or(String::new(), |c| format!("@capability(\"{c}\")\n"));
    format!("\n{of}goal \"{name}\" {{\n  rationale: \"r\"\n  realized_by: [Pay]\n}}\n")
}

/// The map of requirements `intent` really reads. Declared capabilities are
/// used in the other order than they are declared in, and the first of them
/// not at all.
pub fn capabilities(l: &mut CapabilityList) -> Outcome {
    let (declared, undeclared) = (
        u32::try_from(l.declared)?.min(5),
        u32::try_from(l.undeclared)?.min(5),
    );
    let name = |kind: &str, i: u32| format!("{kind} {i}");
    let mut text = String::from(RULE);
    if l.ungrouped {
        text.push_str(&promise(None, "loose"));
    }
    for i in 0..undeclared {
        let group = name("other", i);
        text.push_str(&promise(Some(&group), &format!("of {group}")));
    }
    for i in (1..declared).rev() {
        let group = name("said", i);
        text.push_str(&promise(Some(&group), &format!("of {group}")));
    }
    let said: String = (0..declared)
        .map(|i| format!("  capability \"{}\": \"d\"\n", name("said", i)))
        .collect();
    let product = format!("product \"Shop\" {{\n  summary: \"s\"\n{said}}}\n");
    let orders = if l.readable {
        text
    } else {
        "intent Pay(".into()
    };
    let dir = checkout(&[
        ("products/shop/intents/orders.intent".into(), orders),
        ("products/shop/intents/product.intent".into(), product),
    ]);
    git(&dir.0, &["init", "-q"]);
    let map = product_map::map(&dir.0, &dir.0.join("state"), "shop")?;
    let groups = map["capabilities"].as_array().expect("capabilities");
    let found: Vec<Option<&str>> = groups.iter().map(|g| g["name"].as_str()).collect();
    let mut wanted: Vec<Option<String>> = (0..declared).map(|i| Some(name("said", i))).collect();
    wanted.extend((0..undeclared).map(|i| Some(name("other", i))));
    wanted.extend(l.ungrouped.then_some(None));
    l.in_order = found == wanted.iter().map(Option::as_deref).collect::<Vec<_>>();
    // More than five are as five.
    l.listed = groups.len() as i64
        + (l.declared - i64::from(declared))
        + (l.undeclared - i64::from(undeclared));
    Ok(())
}

#[derive(Debug, Clone)]
pub struct RuleEntry {
    pub bound: bool,
    pub named: bool,
}

pub fn implementation(r: &mut RuleEntry) -> Outcome {
    let call = if r.bound { "Pay" } else { "Ship" };
    let dir = checkout(&[
        ("products/shop/intents/orders.intent".into(), RULE.into()),
        (
            "accept/orders.intent.bind.toml".into(),
            format!("[meta]\nintent_file = \"../products/shop/intents/orders.intent\"\nadapter = \"python-pytest\"\n\n[ops.{call}]\ncall = \"shop.pay({{o}})\"\n"),
        ),
        // Of another requirement file with a rule of the same name.
        (
            "accept/other.intent.bind.toml".into(),
            "[meta]\nintent_file = \"other.intent\"\nadapter = \"go-test\"\n\n[ops.Pay]\ncall = \"Other()\"\n".into(),
        ),
    ]);
    git(&dir.0, &["init", "-q"]);
    let map = product_map::map(&dir.0, &dir.0.join("state"), "shop")?;
    let rule = &map["rules"]["products/shop/intents/orders.intent#Pay"];
    r.named = match rule["implementation"].as_array().map(Vec::as_slice) {
        Some([only]) => {
            only["call"] == "shop.pay({o})" && only["binding"] == "accept/orders.intent.bind.toml"
        }
        // None, or one that is another rule's.
        _ => false,
    };
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{claim, claim_eq};

    #[test]
    fn a_rule_without_a_promise_is_listed_on_its_own() {
        for (rules, promised) in [(7, 5), (3, 0), (4, 4)] {
            let mut l = RuleList {
                readable: true,
                rules,
                promised,
                under_promise: 0,
                unclassified: 0,
            };
            place(&mut l).expect("readable");
            claim_eq!(
                (l.under_promise, l.unclassified),
                (promised, rules - promised)
            );
        }
    }

    #[test]
    fn one_clause_without_evidence_is_enough_for_unproven() {
        // clauses, holding, held before, violated, without evidence
        for (numbers, verdict) in [
            ((5, 4, 0, 0, 1), Shown::Unproven),
            ((5, 4, 0, 0, 0), Shown::Unproven),
            ((5, 3, 1, 0, 0), Shown::Unproven),
            ((5, 5, 0, 0, 0), Shown::Holds),
            ((5, 4, 1, 0, 0), Shown::HeldBefore),
            ((7, 0, 7, 0, 0), Shown::HeldBefore),
            ((5, 4, 0, 1, 0), Shown::Violated),
            ((5, 0, 4, 1, 0), Shown::Violated),
            ((1, 0, 0, 0, 1), Shown::NoEvidence),
        ] {
            let (clauses, holding, held_before, violated, no_evidence) = numbers;
            let mut g = RuleGroup {
                clauses,
                holding,
                held_before,
                violated,
                no_evidence,
                verdict: Shown::NoEvidence,
            };
            summarize(&mut g).expect("counted");
            claim_eq!(g.verdict, verdict, "{g:?}");
        }
    }

    /// Each of the conditions alone is enough, and only all of them make it
    /// evidence of what is there now.
    #[test]
    fn a_result_applies_only_when_nothing_differs() {
        for broken in 0..=6 {
            let fine = |i| i != broken;
            let mut e = Evidence {
                same_commit: fine(0),
                clean_then: fine(1),
                clean_now: fine(2),
                same_config: fine(3),
                same_environment: fine(4),
                intact: fine(5),
                applies: broken != 6,
            };
            judge(&mut e).expect("judged");
            claim_eq!(e.applies, broken == 6, "{e:?}");
        }
    }

    #[test]
    fn a_pass_that_does_not_apply_is_not_shown_as_holding() {
        for (found, applies, shown) in [
            (Finding::Holding, true, Shown::Holds),
            (Finding::Holding, false, Shown::HeldBefore),
            (Finding::Violating, true, Shown::Violated),
            (Finding::Violating, false, Shown::Violated),
            (Finding::Undecided, false, Shown::Unproven),
        ] {
            let mut c = ClauseView {
                has_evidence: true,
                found,
                applies,
                shown: Shown::NoEvidence,
                marked_current: !applies,
            };
            show_clause(&mut c).expect("shown");
            claim_eq!((c.shown, c.marked_current), (shown, applies), "{c:?}");
        }
    }

    #[test]
    fn capabilities_come_as_declared_and_none_is_left_out() {
        for (declared, undeclared, ungrouped) in [
            (3, 0, true),
            (3, 2, true),
            (4, 1, false),
            (0, 2, true),
            (0, 0, true),
        ] {
            let mut l = CapabilityList {
                readable: true,
                declared,
                undeclared,
                ungrouped,
                listed: -1,
                in_order: false,
            };
            capabilities(&mut l).expect("read");
            claim_eq!(
                l.listed,
                declared + undeclared + i64::from(ungrouped),
                "{l:?}"
            );
            claim!(l.in_order, "{l:?}");
        }
    }

    #[test]
    fn an_entry_is_named_only_when_a_binding_has_one() {
        for bound in [true, false] {
            let mut r = RuleEntry {
                bound,
                named: !bound,
            };
            implementation(&mut r).expect("read");
            claim_eq!(r.named, bound);
        }
    }

    #[test]
    fn every_group_lists_all_of_its_changes() {
        let mut c = ChangeList {
            refusing: 2,
            weaker: 3,
            stronger: 1,
            undetermined: 4,
            refusing_shown: 0,
            weaker_shown: 0,
            stronger_shown: 0,
            undetermined_shown: 0,
        };
        group(&mut c).expect("grouped");
        claim_eq!((c.refusing_shown, c.weaker_shown), (2, 3), "{c:?}");
        claim_eq!((c.stronger_shown, c.undetermined_shown), (1, 4), "{c:?}");
    }

    #[test]
    fn a_search_says_how_many_it_does_not_show() {
        for (matching, limit, shown, more) in [(40, 30, 30, 10), (0, 30, 0, 0), (5, 5, 5, 0)] {
            let mut s = SpecSearch {
                asked: true,
                matching,
                limit,
                shown: 9,
                more: 9,
            };
            find(&mut s).expect("found");
            claim_eq!((s.shown, s.more), (shown, more), "{s:?}");
        }
    }

    #[test]
    fn every_record_with_the_number_is_opened() {
        for records in [1, 2, 3] {
            let mut r = SourceRef { records, opened: 0 };
            open_source(&mut r).expect("there");
            claim_eq!(r.opened, records);
        }
        claim!(open_source(&mut SourceRef {
            records: 0,
            opened: 0
        })
        .is_err());
    }

    /// Words of a clause and of the source are found as well, in this very repository.
    #[test]
    fn a_rule_is_found_by_its_clause_and_by_its_source() {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
        let names = |query: &str| -> Vec<String> {
            let found = cli_ux::specs::find(std::path::Path::new(root), query, 500);
            let hits = found.expect("found").hits;
            hits.into_iter().map(|h| h.name).collect()
        };
        claim!(names("l.finished <= l.asked").contains(&"ListJobs".to_string()));
        claim!(names("PDR-031 ReadLog").contains(&"ReadLog".to_string()));
    }
}
