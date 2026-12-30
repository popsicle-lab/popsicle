//! WAL → RunReport aggregation (ADR-002 / T-TEL-0004).

use std::collections::BTreeMap;
use std::path::Path;

use serde::Serialize;

use crate::wal::{read_wal_lines, WalLine};

#[derive(Debug, Clone, Serialize)]
pub struct StageReport {
    pub name: String,
    pub skill: Option<String>,
    pub completed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SkillCheckCounts {
    pub passed: u32,
    pub failed: u32,
}

#[derive(Debug, Clone, Serialize)]
pub struct DocChecksReport {
    pub total: u32,
    pub passed: u32,
    pub failed: u32,
    pub by_skill: BTreeMap<String, SkillCheckCounts>,
}

/// Stage checks the engine evaluated: run, or taken over from an earlier
/// result on the same commit.
#[derive(Debug, Clone, Default, Serialize)]
pub struct ChecksReport {
    pub executed: u32,
    pub reused: u32,
    /// Seconds the reused results originally took.
    pub saved_s: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct AgentCoverageReport {
    pub gen_ai_chat: bool,
    pub decision: bool,
    /// Passed doc checks with no matching Agent span on the same `doc_id`.
    pub gaps: Vec<AgentSpanGap>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AgentSpanGap {
    pub doc_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skill: Option<String>,
    /// Missing span names, e.g. `gen_ai.chat`.
    pub missing: Vec<&'static str>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RunReport {
    pub run_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub issue_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pipeline: Option<String>,
    pub span_count: u32,
    pub stages: Vec<StageReport>,
    pub doc_checks: DocChecksReport,
    pub checks: ChecksReport,
    pub agent_coverage: AgentCoverageReport,
    pub status: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct RecentReport {
    pub runs: Vec<RunReport>,
    pub run_count: u32,
    pub doc_check_failures: u32,
    pub runs_with_gen_ai: u32,
    pub runs_with_agent_gaps: u32,
    pub total_agent_gaps: u32,
    pub status: &'static str,
}

pub fn report_run(workspace_root: &Path, run_id: &str) -> RunReport {
    let lines = read_wal_lines(workspace_root, run_id);
    if lines.is_empty() && !wal_exists(workspace_root, run_id) {
        return empty_run_report(run_id, "degraded");
    }
    build_run_report(run_id, lines, "ok")
}

pub fn report_recent(workspace_root: &Path, limit: usize) -> RecentReport {
    let ids = list_run_ids(workspace_root, limit);
    if ids.is_empty() {
        return RecentReport {
            runs: vec![],
            run_count: 0,
            doc_check_failures: 0,
            runs_with_gen_ai: 0,
            runs_with_agent_gaps: 0,
            total_agent_gaps: 0,
            status: "degraded",
        };
    }
    let mut runs = Vec::new();
    let mut doc_check_failures = 0u32;
    let mut runs_with_gen_ai = 0u32;
    let mut runs_with_agent_gaps = 0u32;
    let mut total_agent_gaps = 0u32;
    for id in &ids {
        let report = report_run(workspace_root, id);
        doc_check_failures += report.doc_checks.failed;
        if report.agent_coverage.gen_ai_chat {
            runs_with_gen_ai += 1;
        }
        let gap_count = report.agent_coverage.gaps.len() as u32;
        if gap_count > 0 {
            runs_with_agent_gaps += 1;
            total_agent_gaps += gap_count;
        }
        runs.push(report);
    }
    RecentReport {
        run_count: runs.len() as u32,
        doc_check_failures,
        runs_with_gen_ai,
        runs_with_agent_gaps,
        total_agent_gaps,
        runs,
        status: "ok",
    }
}

/// One-line summary for `docs/PROJECT_CONTEXT.md` §现在状态 (doc-sync-weekly).
pub fn health_summary_line(workspace_root: &Path, limit: usize) -> String {
    let recent = report_recent(workspace_root, limit);
    if recent.run_count == 0 {
        return "最近无 WAL run（telemetry 旁路未写入或未配置）".into();
    }
    format!(
        "最近 {} 个 run；doc_check 失败 {} 次；{} 个 run 含 gen_ai；{} 个 run 共 {} 处 stage-doc 缺 Agent span",
        recent.run_count,
        recent.doc_check_failures,
        recent.runs_with_gen_ai,
        recent.runs_with_agent_gaps,
        recent.total_agent_gaps
    )
}

fn wal_exists(workspace_root: &Path, run_id: &str) -> bool {
    !read_wal_lines(workspace_root, run_id).is_empty()
}

fn empty_run_report(run_id: &str, status: &'static str) -> RunReport {
    RunReport {
        run_id: run_id.to_string(),
        issue_key: None,
        pipeline: None,
        span_count: 0,
        stages: vec![],
        doc_checks: empty_doc_checks(),
        checks: ChecksReport::default(),
        agent_coverage: AgentCoverageReport {
            gen_ai_chat: false,
            decision: false,
            gaps: vec![],
        },
        status,
    }
}

fn build_run_report(run_id: &str, lines: Vec<WalLine>, status: &'static str) -> RunReport {
    let mut issue_key = None;
    let mut pipeline = None;
    let mut stages: BTreeMap<String, StageReport> = BTreeMap::new();
    let mut doc_checks = empty_doc_checks();
    let mut checks = ChecksReport::default();
    let mut agent = AgentCoverageReport {
        gen_ai_chat: false,
        decision: false,
        gaps: vec![],
    };
    let mut passed_docs: Vec<(String, Option<String>)> = Vec::new();
    let mut gen_ai_docs = std::collections::BTreeSet::new();

    for line in &lines {
        if issue_key.is_none() {
            issue_key = attr(line, "popsicle.issue_key");
        }
        if pipeline.is_none() {
            pipeline = attr(line, "popsicle.pipeline");
        }
        match line.span.as_str() {
            "gen_ai.chat" => {
                agent.gen_ai_chat = true;
                if let Some(doc) = doc_id_from_line(line) {
                    gen_ai_docs.insert(doc);
                }
            }
            "popsicle.decision" => agent.decision = true,
            "popsicle.doc.check" => {
                doc_checks.total += 1;
                let skill = attr(line, "popsicle.skill").unwrap_or_else(|| "unknown".into());
                let passed = attr(line, "popsicle.doc_check.passed")
                    .map(|v| v == "true")
                    .unwrap_or(false);
                let entry = doc_checks
                    .by_skill
                    .entry(skill.clone())
                    .or_insert(SkillCheckCounts {
                        passed: 0,
                        failed: 0,
                    });
                if passed {
                    doc_checks.passed += 1;
                    entry.passed += 1;
                    if let Some(doc_id) = attr(line, "popsicle.doc_id") {
                        passed_docs.push((doc_id, Some(skill)));
                    }
                } else {
                    doc_checks.failed += 1;
                    entry.failed += 1;
                }
            }
            "popsicle.check" => {
                if attr(line, "popsicle.check.outcome").as_deref() == Some("reused") {
                    checks.reused += 1;
                } else {
                    checks.executed += 1;
                }
                checks.saved_s += attr(line, "popsicle.check.saved_s")
                    .and_then(|s| s.parse::<u64>().ok())
                    .unwrap_or(0);
            }
            "popsicle.stage.complete" => {
                let name = attr(line, "popsicle.stage").unwrap_or_else(|| "unknown".into());
                let skill = attr(line, "popsicle.skill");
                let duration_ms = attr(line, "popsicle.duration_ms").and_then(|s| s.parse().ok());
                stages.insert(
                    name.clone(),
                    StageReport {
                        name,
                        skill,
                        completed: true,
                        duration_ms,
                    },
                );
            }
            "popsicle.run.start" => {
                let name = attr(line, "popsicle.stage").unwrap_or_else(|| "start".into());
                let skill = attr(line, "popsicle.skill");
                stages.entry(name.clone()).or_insert(StageReport {
                    name,
                    skill,
                    completed: false,
                    duration_ms: None,
                });
            }
            _ => {}
        }
    }

    agent.gaps = build_agent_gaps(&passed_docs, &gen_ai_docs);

    RunReport {
        run_id: run_id.to_string(),
        issue_key,
        pipeline,
        span_count: lines.len() as u32,
        stages: stages.into_values().collect(),
        doc_checks,
        checks,
        agent_coverage: agent,
        status,
    }
}

fn empty_doc_checks() -> DocChecksReport {
    DocChecksReport {
        total: 0,
        passed: 0,
        failed: 0,
        by_skill: BTreeMap::new(),
    }
}

fn attr(line: &WalLine, key: &str) -> Option<String> {
    line.attributes.get(key).cloned()
}

fn doc_id_from_line(line: &WalLine) -> Option<String> {
    attr(line, "popsicle.doc_id").or_else(|| attr(line, "doc"))
}

fn build_agent_gaps(
    passed_docs: &[(String, Option<String>)],
    gen_ai_docs: &std::collections::BTreeSet<String>,
) -> Vec<AgentSpanGap> {
    let mut gaps = Vec::new();
    for (doc_id, skill) in passed_docs {
        let mut missing = Vec::new();
        if !gen_ai_docs.contains(doc_id) {
            missing.push("gen_ai.chat");
        }
        if !missing.is_empty() {
            gaps.push(AgentSpanGap {
                doc_id: doc_id.clone(),
                skill: skill.clone(),
                missing,
            });
        }
    }
    gaps
}

fn list_run_ids(workspace_root: &Path, limit: usize) -> Vec<String> {
    crate::wal::recent_run_ids(workspace_root, limit.max(1))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::wal::append_span;

    fn tmp() -> std::path::PathBuf {
        crate::test_support::checkout("report")
    }

    #[test]
    fn report_aggregates_stage_and_doc_check() {
        let root = tmp();
        let run = "run-rpt";
        let mut base = BTreeMap::new();
        base.insert("popsicle.issue_key".into(), "PROJ-1".into());
        base.insert("popsicle.pipeline".into(), "feature-delivery".into());
        base.insert("popsicle.stage".into(), "implement".into());
        base.insert("popsicle.skill".into(), "shadow-implementer".into());
        append_span(&root, run, "popsicle.run.start", &base).unwrap();
        append_span(&root, run, "popsicle.stage.complete", &base).unwrap();
        let mut check = base.clone();
        check.insert("popsicle.doc_check.passed".into(), "true".into());
        append_span(&root, run, "popsicle.doc.check", &check).unwrap();
        append_span(&root, run, "gen_ai.chat", &base).unwrap();

        let r = report_run(&root, run);
        assert_eq!(r.status, "ok");
        assert_eq!(r.span_count, 4);
        assert_eq!(r.issue_key.as_deref(), Some("PROJ-1"));
        assert_eq!(r.doc_checks.total, 1);
        assert_eq!(r.doc_checks.passed, 1);
        assert!(r.agent_coverage.gen_ai_chat);
        assert!(r.agent_coverage.gaps.is_empty());
        assert!(r
            .stages
            .iter()
            .any(|s| s.name == "implement" && s.completed));
    }

    #[test]
    fn report_counts_executed_and_reused_checks_apart() {
        let root = tmp();
        let run = "run-checks";
        for (outcome, saved) in [("executed", "0"), ("reused", "90"), ("reused", "30")] {
            let attrs = BTreeMap::from([
                ("popsicle.check.outcome".to_string(), outcome.to_string()),
                ("popsicle.check.saved_s".to_string(), saved.to_string()),
            ]);
            append_span(&root, run, "popsicle.check", &attrs).unwrap();
        }
        let checks = report_run(&root, run).checks;
        assert_eq!(
            (checks.executed, checks.reused, checks.saved_s),
            (1, 2, 120)
        );
    }

    #[test]
    fn report_lists_agent_gaps_per_passed_doc() {
        let root = tmp();
        let run = "run-gaps";
        let mut base = BTreeMap::new();
        base.insert("popsicle.issue_key".into(), "PROJ-1".into());
        base.insert("popsicle.pipeline".into(), "feature-delivery".into());
        base.insert("popsicle.skill".into(), "shadow-implementer".into());

        let mut doc1 = base.clone();
        doc1.insert("popsicle.doc_id".into(), "doc-a".into());
        doc1.insert("popsicle.doc_check.passed".into(), "true".into());
        append_span(&root, run, "popsicle.doc.check", &doc1).unwrap();

        let mut doc2 = base.clone();
        doc2.insert("popsicle.doc_id".into(), "doc-b".into());
        doc2.insert("popsicle.skill".into(), "equivalence-baseline".into());
        doc2.insert("popsicle.doc_check.passed".into(), "true".into());
        append_span(&root, run, "popsicle.doc.check", &doc2).unwrap();

        let mut gen_ai = base.clone();
        gen_ai.insert("doc".into(), "doc-a".into());
        append_span(&root, run, "gen_ai.chat", &gen_ai).unwrap();

        let r = report_run(&root, run);
        assert_eq!(r.agent_coverage.gaps.len(), 1);
        assert_eq!(r.agent_coverage.gaps[0].doc_id, "doc-b");
        assert_eq!(r.agent_coverage.gaps[0].missing, vec!["gen_ai.chat"]);
    }

    #[test]
    fn missing_wal_is_degraded_fail_open() {
        let root = tmp();
        let r = report_run(&root, "no-such-run");
        assert_eq!(r.status, "degraded");
        assert_eq!(r.span_count, 0);
    }

    #[test]
    fn health_summary_empty_runs() {
        let root = tmp();
        let line = health_summary_line(&root, 5);
        assert!(line.contains("无 WAL"));
    }
}
