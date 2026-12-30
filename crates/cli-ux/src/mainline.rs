//! `popsicle mainline`: is the default branch healthy, since when not, and
//! which pull request can go next (PDR-025). It only looks and advises.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use serde::Serialize;
use serde_json::{json, Value};
use storage::{WorkspaceError, WorkspaceStore};

use crate::github::Host;
use crate::topics;
use crate::workspace::LocalWorkspace;

/// Commits of the default branch looked at, merged ones included.
const HISTORY: u32 = 100;
const PULL_REQUESTS: u32 = 50;

/// What is known about one check on one commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Passed,
    Failed,
    /// Canceled, skipped or still running: neither.
    Unknown,
}

/// A commit the default branch went through, by merging or directly.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Step {
    pub commit: String,
    pub title: String,
    pub at: String,
    pub pull_request: Option<u64>,
    pub checks: BTreeMap<String, State>,
}

/// One check on the default branch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Health {
    pub check: String,
    /// The last thing known; not necessarily about the newest commit.
    pub state: State,
    /// The commit `state` is about.
    pub as_of: Option<String>,
    pub last_good: Option<String>,
    pub first_bad: Option<String>,
    /// Steps after the last good one, up to the first bad one.
    pub between: Vec<Step>,
    /// The step that broke it, when it can only have been that one.
    pub blamed: Option<String>,
}

/// The state of every check seen on `steps`, newest first.
///
/// `cli-ux/external#BlameMerge`.
pub fn health(steps: &[Step]) -> Vec<Health> {
    let names: BTreeSet<&String> = steps.iter().flat_map(|s| s.checks.keys()).collect();
    let one = |name: &String| {
        let known: Vec<(usize, State)> = steps
            .iter()
            .enumerate()
            .filter_map(|(i, s)| Some((i, *s.checks.get(name)?)))
            .filter(|(_, state)| *state != State::Unknown)
            .collect();
        let mut out = Health {
            check: name.clone(),
            state: known.first().map_or(State::Unknown, |(_, s)| *s),
            as_of: known.first().map(|(i, _)| steps[*i].commit.clone()),
            last_good: None,
            first_bad: None,
            between: Vec::new(),
            blamed: None,
        };
        let good = known.iter().find(|(_, s)| *s == State::Passed);
        let good = good.map(|(i, _)| *i);
        out.last_good = good.map(|i| steps[i].commit.clone());
        if out.state != State::Failed {
            return out;
        }
        // The oldest failure that no success came after.
        let since = good.unwrap_or(steps.len());
        let bad = known.iter().rfind(|(i, _)| *i < since).map(|(i, _)| *i);
        out.first_bad = bad.map(|i| steps[i].commit.clone());
        if let (Some(bad), Some(good)) = (bad, good) {
            out.between = steps[bad..good].to_vec();
            if let [only] = &out.between[..] {
                out.blamed = Some(only.commit.clone());
            }
        }
        out
    };
    names
        .into_iter()
        .filter(|name| !is_dropped(steps, name))
        .map(one)
        .collect()
}

/// The workflow has finished on a newer commit without this check: it is not
/// part of it any more, and its last failure would stay forever.
fn is_dropped(steps: &[Step], name: &str) -> bool {
    let Some((workflow, _)) = name.split_once(" / ") else {
        return false;
    };
    let newer = steps.iter().take_while(|s| !s.checks.contains_key(name));
    newer.into_iter().any(|s| {
        let mut same = s
            .checks
            .iter()
            .filter(|(n, _)| n.split_once(" / ").is_some_and(|(w, _)| w == workflow))
            .peekable();
        same.peek().is_some() && same.all(|(_, state)| *state != State::Unknown)
    })
}

/// An open pull request.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Open {
    pub number: u64,
    pub title: String,
    pub url: String,
    pub branch: String,
    pub head: String,
    pub issues: Vec<String>,
    pub draft: bool,
    /// `None`: not known (yet).
    pub mergeable: Option<bool>,
    pub behind_by: Option<u64>,
    pub checks: BTreeMap<String, State>,
    /// Why it has no independent review; `None`: it has one, or needs none.
    pub unreviewed: Option<String>,
    /// What it has to wait for: `#12`, or an issue without a pull request.
    pub waits_for: Vec<String>,
}

/// Why it should not be merged now; empty: it can be.
///
/// `cli-ux/external#SuggestMerge`.
pub fn obstacles(pr: &Open) -> Vec<String> {
    let mut out = Vec::new();
    if !pr.waits_for.is_empty() {
        out.push(format!("merge {} first", pr.waits_for.join(", ")));
    }
    if let Some(why) = &pr.unreviewed {
        out.push(format!("it needs an independent review: {why}"));
    }
    if pr.draft {
        out.push("it is a draft".into());
    }
    match pr.mergeable {
        Some(true) => {}
        Some(false) => out.push("it conflicts with its base".into()),
        None => out.push("GitHub has not worked out yet whether it conflicts".into()),
    }
    match pr.behind_by {
        Some(0) => {}
        Some(n) => out.push(format!(
            "its base went on by {n} commit(s): what was verified is older"
        )),
        None => out.push("it is not known how far it is behind its base".into()),
    }
    let of = |state: State| -> Vec<&str> {
        let found = pr.checks.iter().filter(|(_, s)| **s == state);
        found.map(|(name, _)| name.as_str()).collect()
    };
    let (failed, unknown) = (of(State::Failed), of(State::Unknown));
    if !failed.is_empty() {
        out.push(format!("failed: {}", failed.join(", ")));
    }
    if !unknown.is_empty() {
        out.push(format!("no result yet: {}", unknown.join(", ")));
    }
    if pr.checks.is_empty() {
        out.push("nothing has checked its head".into());
    }
    out
}

const CONTEXTS: &str = "statusCheckRollup { contexts(first: 100) { nodes { __typename \
    ... on CheckRun { name status conclusion checkSuite { workflowRun { workflow { name } } } } \
    ... on StatusContext { context state } } } }";

fn states(rollup: &Value) -> BTreeMap<String, State> {
    let mut out: BTreeMap<String, State> = BTreeMap::new();
    let nodes = rollup["contexts"]["nodes"].as_array();
    for c in nodes.into_iter().flatten() {
        let (name, said) = if c["__typename"] == "StatusContext" {
            (c["context"].as_str(), c["state"].as_str())
        } else {
            (c["name"].as_str(), c["conclusion"].as_str())
        };
        let workflow = c["checkSuite"]["workflowRun"]["workflow"]["name"].as_str();
        let name = match (workflow, name.unwrap_or("?")) {
            (Some(w), name) => format!("{w} / {name}"),
            (None, name) => name.to_string(),
        };
        let state = match said {
            Some("SUCCESS") => State::Passed,
            Some("FAILURE") => State::Failed,
            _ => State::Unknown,
        };
        // The same check from several events: a failure counts.
        let known = out.entry(name).or_insert(state);
        if state == State::Failed || *known == State::Unknown {
            *known = state;
        }
    }
    out
}

/// What GitHub knows: the default branch's steps, newest first, and the open
/// pull requests, oldest first.
fn ask(host: &dyn Host) -> Result<(Vec<Step>, Vec<Open>), WorkspaceError> {
    let (owner, name) = host.repository().split_once('/').unwrap_or_default();
    let query = format!(
        "query($owner: String!, $name: String!) {{ repository(owner: $owner, name: $name) {{ \
           defaultBranchRef {{ target {{ ... on Commit {{ history(first: {HISTORY}) {{ nodes {{ \
             oid messageHeadline committedDate parents(first: 1) {{ nodes {{ oid }} }} \
             associatedPullRequests(first: 1) {{ nodes {{ number }} }} {CONTEXTS} }} }} }} }} }} \
           pullRequests(states: OPEN, first: {PULL_REQUESTS}, orderBy: {{field: CREATED_AT, direction: ASC}}) {{ nodes {{ \
             number title url isDraft mergeable headRefName headRefOid baseRefName \
             commits(last: 1) {{ nodes {{ commit {{ {CONTEXTS} }} }} }} }} }} }} }}"
    );
    let body = json!({ "query": query, "variables": { "owner": owner, "name": name } });
    let answer = host.api("POST", "graphql", Some(&body))?;
    let repository = &answer["data"]["repository"];
    if repository.is_null() {
        return Err(WorkspaceError::InvalidState(format!(
            "github:{} could not be read: {}",
            host.repository(),
            answer["errors"][0]["message"]
                .as_str()
                .unwrap_or("no reason given")
        )));
    }
    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
    let history = &repository["defaultBranchRef"]["target"]["history"]["nodes"];
    let history: Vec<&Value> = history.as_array().into_iter().flatten().collect();
    let by_oid: BTreeMap<&str, &Value> = history
        .iter()
        .filter_map(|c| Some((c["oid"].as_str()?, *c)))
        .collect();
    // Only what the branch itself went through, not what was merged into it.
    let mut steps = Vec::new();
    let mut at = history.first().and_then(|c| c["oid"].as_str());
    while let Some(c) = at.and_then(|oid| by_oid.get(oid)) {
        steps.push(Step {
            commit: text(&c["oid"]),
            title: text(&c["messageHeadline"]),
            at: text(&c["committedDate"]),
            pull_request: c["associatedPullRequests"]["nodes"][0]["number"].as_u64(),
            checks: states(&c["statusCheckRollup"]),
        });
        at = c["parents"]["nodes"][0]["oid"].as_str();
    }
    let mut open = Vec::new();
    for pr in repository["pullRequests"]["nodes"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let (base, head) = (text(&pr["baseRefName"]), text(&pr["headRefOid"]));
        let path = format!("repos/{}/compare/{base}...{head}", host.repository());
        let compared = host.api("GET", &path, None).ok();
        open.push(Open {
            number: pr["number"].as_u64().unwrap_or(0),
            title: text(&pr["title"]),
            url: text(&pr["url"]),
            branch: text(&pr["headRefName"]),
            head,
            issues: Vec::new(),
            draft: pr["isDraft"] == true,
            mergeable: match pr["mergeable"].as_str() {
                Some("MERGEABLE") => Some(true),
                Some("CONFLICTING") => Some(false),
                _ => None,
            },
            behind_by: compared.and_then(|c| c["behind_by"].as_u64()),
            checks: states(&pr["commits"]["nodes"][0]["commit"]["statusCheckRollup"]),
            unreviewed: None,
            waits_for: Vec::new(),
        });
    }
    Ok((steps, open))
}

/// The issues each branch delivers.
fn issues_of(store: &LocalWorkspace) -> Result<BTreeMap<String, Vec<String>>, WorkspaceError> {
    let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for topic in topics::list(&store.workspace)? {
        let members = topic.members.into_iter().map(|m| m.issue);
        out.entry(topic.branch).or_default().extend(members);
    }
    for issue in store.list_issues()? {
        out.entry(format!("idd/{}", issue.key))
            .or_default()
            .push(issue.key.clone());
        for run in store.run_ids_for_issue(&issue.key) {
            if let Some(branch) = store.run_row(&run)?.and_then(|r| r.branch) {
                let known = out.entry(branch).or_default();
                if !known.contains(&issue.key) {
                    known.push(issue.key.clone());
                }
            }
        }
    }
    Ok(out)
}

/// Which pull requests have to go before which.
fn order(store: &LocalWorkspace, open: &mut [Open]) -> Result<(), WorkspaceError> {
    let issues = issues_of(store)?;
    for pr in open.iter_mut() {
        pr.issues = issues.get(&pr.branch).cloned().unwrap_or_default();
    }
    // A run started in a directory made for another one: by its last commit.
    for issue in store.list_issues()? {
        let Some(run) = store.run_ids_for_issue(&issue.key).pop() else {
            continue;
        };
        let head = store.run_head(&run)?;
        let pr = open.iter_mut().find(|pr| Some(&pr.head) == head.as_ref());
        if let Some(pr) = pr.filter(|pr| !pr.issues.contains(&issue.key)) {
            pr.issues.push(issue.key);
        }
    }
    let carried: BTreeMap<String, u64> = open
        .iter()
        .flat_map(|pr| pr.issues.iter().map(|i| (i.clone(), pr.number)))
        .collect();
    for pr in open.iter_mut() {
        let mut waits = BTreeSet::new();
        for issue in &pr.issues {
            for on in topics::dependencies(&store.workspace, issue)? {
                match carried.get(&on) {
                    Some(number) if *number == pr.number => {}
                    Some(number) => {
                        waits.insert(format!("#{number}"));
                    }
                    // Its pull request is merged, or it never needed one.
                    None if store.get_issue(&on).is_ok_and(|i| i.status == "done") => {}
                    None => {
                        waits.insert(on);
                    }
                }
            }
        }
        pr.waits_for = waits.into_iter().collect();
    }
    let waits: BTreeMap<u64, Vec<u64>> = open
        .iter()
        .map(|pr| {
            let on = pr.waits_for.iter().filter_map(|w| w.strip_prefix('#'));
            (pr.number, on.filter_map(|n| n.parse().ok()).collect())
        })
        .collect();
    // Dependencies have no circles, so this ends.
    fn depth(of: u64, waits: &BTreeMap<u64, Vec<u64>>) -> usize {
        let on = waits.get(&of).map(Vec::as_slice).unwrap_or_default();
        on.iter().map(|n| 1 + depth(*n, waits)).max().unwrap_or(0)
    }
    open.sort_by_key(|pr| {
        let blocked = obstacles(pr).len();
        (depth(pr.number, &waits), blocked.min(1), pr.number)
    });
    Ok(())
}

/// Everything `popsicle mainline` shows.
pub fn look(host: &dyn Host, store: &LocalWorkspace) -> Result<Value, WorkspaceError> {
    let (steps, mut open) = ask(host)?;
    if crate::wrapup::review_required(&store.workspace.root) {
        for pr in &mut open {
            pr.unreviewed = match crate::wrapup::read_pull(host, pr.number) {
                Ok(pull) => crate::wrapup::unreviewed(&pull),
                Err(_) => Some("its reviews could not be read".into()),
            };
        }
    }
    order(store, &mut open)?;
    let open: Vec<Value> = open
        .iter()
        .map(|pr| {
            let mut v = json!(pr);
            let obstacles = obstacles(pr);
            v["can_merge"] = obstacles.is_empty().into();
            v["obstacles"] = json!(obstacles);
            v
        })
        .collect();
    Ok(json!({
        "repository": host.repository(),
        "branch": host.default_branch(),
        "asked_at": storage::time::now_rfc3339(),
        "health": health(&steps),
        "steps": steps,
        "open": open,
    }))
}

/// The terminal form of `popsicle mainline`.
pub fn text(response: &crate::CommandResponse) -> Option<String> {
    let v: Value = serde_json::from_str(response.fields.get("mainline")?).ok()?;
    let s = |v: &Value| v.as_str().unwrap_or("-").to_string();
    let short = |v: &Value| s(v).chars().take(10).collect::<String>();
    let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
    let mut out = format!("{} {}\n", s(&v["repository"]), s(&v["branch"]));
    if list(&v["health"]).is_empty() {
        out.push_str("  nothing has checked it\n");
    }
    for h in list(&v["health"]) {
        let _ = write!(out, "  {:<8} {}", s(&h["state"]), s(&h["check"]));
        if h["as_of"].is_string() {
            let _ = write!(out, "  (as of {})", short(&h["as_of"]));
        }
        out.push('\n');
        if h["state"] != "failed" {
            continue;
        }
        let since = short(&h["first_bad"]);
        if h["last_good"].is_null() {
            let _ = writeln!(
                out,
                "    failing at least since {since}; no earlier success is known"
            );
            continue;
        }
        let _ = writeln!(
            out,
            "    good at {}, failing since {since}",
            short(&h["last_good"])
        );
        let single = h["blamed"].is_string();
        let _ = writeln!(
            out,
            "    {}",
            if single {
                "broken by:"
            } else {
                "one of these broke it; which one is not known:"
            }
        );
        for step in list(&h["between"]) {
            let pr = step["pull_request"].as_u64();
            let pr = pr.map_or(String::new(), |n| format!("#{n} "));
            let _ = writeln!(
                out,
                "      {} {pr}{}",
                short(&step["commit"]),
                s(&step["title"])
            );
        }
    }
    let open = list(&v["open"]);
    if !open.is_empty() {
        out.push_str("open pull requests, in the order to merge them:\n");
    }
    for pr in open {
        let mark = if pr["can_merge"] == true {
            "ready"
        } else {
            "wait "
        };
        let issues: Vec<String> = list(&pr["issues"]).iter().map(s).collect();
        let _ = writeln!(
            out,
            "  {mark} #{} {} {}",
            pr["number"],
            s(&pr["title"]),
            issues.join(", ")
        );
        for why in list(&pr["obstacles"]) {
            let _ = writeln!(out, "        {}", s(&why));
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn steps(states: &[(&str, Option<State>)]) -> Vec<Step> {
        states
            .iter()
            .map(|(commit, state)| Step {
                commit: commit.to_string(),
                title: String::new(),
                at: String::new(),
                pull_request: None,
                checks: state.iter().map(|s| ("ci".to_string(), *s)).collect(),
            })
            .collect()
    }

    fn ci(states: &[(&str, Option<State>)]) -> Health {
        health(&steps(states)).remove(0)
    }

    #[test]
    fn a_break_lies_between_the_last_success_and_the_first_failure_after_it() {
        use State::*;
        let h = ci(&[
            ("e", None),
            ("d", Some(Failed)),
            ("c", Some(Failed)),
            ("b", Some(Passed)),
            ("a", Some(Failed)),
        ]);
        assert_eq!((h.state, h.as_of.as_deref()), (Failed, Some("d")));
        assert_eq!(h.last_good.as_deref(), Some("b"));
        assert_eq!(h.first_bad.as_deref(), Some("c"));
        assert_eq!(h.blamed.as_deref(), Some("c"));

        // `c` was canceled: it could have been `c` or `d`.
        let h = ci(&[
            ("d", Some(Failed)),
            ("c", Some(Unknown)),
            ("b", Some(Passed)),
        ]);
        assert_eq!(h.between.len(), 2);
        assert_eq!(h.blamed, None);

        // An older failure is over; a running check does not hide a success.
        let h = ci(&[
            ("c", Some(Unknown)),
            ("b", Some(Passed)),
            ("a", Some(Failed)),
        ]);
        assert_eq!((h.state, h.first_bad, h.blamed), (Passed, None, None));

        // Never seen green: nobody to blame.
        let h = ci(&[("b", Some(Failed)), ("a", Some(Failed))]);
        assert_eq!((h.first_bad.as_deref(), h.blamed), (Some("a"), None));
        assert_eq!(ci(&[("a", Some(Unknown))]).state, Unknown);
    }

    #[test]
    fn a_check_its_workflow_no_longer_has_is_left_out() {
        let step = |checks: &[(&str, State)]| Step {
            checks: checks.iter().map(|(n, s)| (n.to_string(), *s)).collect(),
            ..steps(&[("x", None)]).remove(0)
        };
        let old = step(&[("CI / a", State::Passed), ("CI / old", State::Failed)]);
        let names = |newest: Step| -> Vec<String> {
            let all = health(&[newest, old.clone()]);
            all.into_iter().map(|h| h.check).collect()
        };
        assert_eq!(names(step(&[("CI / a", State::Passed)])), ["CI / a"]);
        // Not finished, or another workflow: `old` may still come.
        let still = ["CI / a", "CI / old"];
        assert_eq!(names(step(&[("CI / a", State::Unknown)])), still);
        assert_eq!(names(step(&[("Docs / b", State::Passed)]))[..2], still);
    }

    #[test]
    fn a_pull_request_nobody_checked_is_not_ready() {
        let ready = Open {
            mergeable: Some(true),
            behind_by: Some(0),
            checks: BTreeMap::from([("ci".to_string(), State::Passed)]),
            ..Default::default()
        };
        assert!(obstacles(&ready).is_empty());
        for pr in [
            Open {
                checks: BTreeMap::new(),
                ..ready.clone()
            },
            Open {
                checks: BTreeMap::from([("ci".to_string(), State::Unknown)]),
                ..ready.clone()
            },
            Open {
                mergeable: None,
                ..ready.clone()
            },
            Open {
                behind_by: None,
                ..ready.clone()
            },
            Open {
                draft: true,
                ..ready.clone()
            },
        ] {
            assert_eq!(obstacles(&pr).len(), 1, "{pr:?}");
        }
    }
}
