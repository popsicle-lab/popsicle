//! Project progress generated from the state db (`popsicle context`, ADR-037).
//!
//! Replaces the hand-written "current status" section of `PROJECT_CONTEXT.md`:
//! active runs (stage, worktree, claim), recently closed issues with the
//! one-line conclusion of their closing document, open items left in stage
//! documents, and the latest acceptance check.

use serde::Serialize;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ContextReport {
    pub generated_at: String,
    pub product: Option<String>,
    pub active: Vec<ActiveRun>,
    pub recently_closed: Vec<ClosedIssue>,
    pub open_items: Vec<OpenItem>,
    pub acceptance: Option<Acceptance>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ActiveRun {
    pub issue_key: String,
    pub title: String,
    pub product: String,
    pub run_id: String,
    pub pipeline: String,
    pub stage: String,
    pub stage_index: i64,
    pub total_stages: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worktree_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub claimed_by: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lease_expires_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_note: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ClosedIssue {
    pub key: String,
    pub title: String,
    pub product: String,
    /// First line of the `## Summary` (or `## 结论`) of the run's last document.
    pub conclusion: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct OpenItem {
    pub issue_key: String,
    pub doc_id: String,
    pub item: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Acceptance {
    pub issue_key: String,
    pub run_id: String,
    pub status: String,
    pub detail: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub evidence: Option<String>,
    pub commit: Option<String>,
    /// Why it says nothing about what is there now; empty: it does.
    pub misfits: Vec<crate::reason::Reason>,
    /// Clauses the check let through without proof: the project's policy
    /// passed it, not every clause. `None`: the reports do not tell.
    pub unproven: Option<u32>,
}

/// First non-empty line under `## Summary`, falling back to `## 结论`.
pub fn conclusion_of(doc: &str) -> Option<String> {
    ["## Summary", "## 结论"].iter().find_map(|heading| {
        let mut lines = doc.lines().skip_while(|l| l.trim() != *heading).skip(1);
        lines
            .by_ref()
            .take_while(|l| !l.starts_with("## "))
            .map(str::trim)
            .find(|l| !l.is_empty() && !l.starts_with('>'))
            .map(str::to_string)
    })
}

/// Entries of `open_items:` lists in a document's YAML blocks, without `none`.
pub fn open_items_of(doc: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut inside = false;
    for line in doc.lines() {
        if line.trim_start().starts_with("open_items:") {
            inside = true;
            continue;
        }
        if !inside {
            continue;
        }
        match line.trim_start().strip_prefix("- ") {
            Some(item) if line.starts_with("  ") => {
                let item = item.trim();
                let lowered = item.to_ascii_lowercase();
                if !(lowered.starts_with("none") || item.is_empty()) {
                    out.push(item.to_string());
                }
            }
            _ => inside = false,
        }
    }
    out
}

/// Markdown rendering for agents and humans.
pub fn render_markdown(r: &ContextReport) -> String {
    let mut md = format!(
        "# 项目进度{}\n\n> 由 `popsicle context` 从状态库生成（{}）\n\n## 进行中\n\n",
        r.product
            .as_deref()
            .map(|p| format!(" — {p}"))
            .unwrap_or_default(),
        r.generated_at
    );
    if r.active.is_empty() {
        md.push_str("（无）\n");
    }
    for a in &r.active {
        md.push_str(&format!(
            "- **{}** {}（{}）：`{}` 阶段 {}/{} `{}`",
            a.issue_key,
            a.title,
            a.product,
            a.pipeline,
            a.stage_index + 1,
            a.total_stages,
            a.stage
        ));
        if let Some(w) = &a.worktree_path {
            md.push_str(&format!("，worktree `{w}`"));
        }
        if let Some(c) = &a.claimed_by {
            md.push_str(&format!(
                "，认领 {c} 至 {}",
                a.lease_expires_at.as_deref().unwrap_or("?")
            ));
        }
        md.push('\n');
        if let Some(n) = &a.last_note {
            md.push_str(&format!("  - 最近记录：{n}\n"));
        }
    }
    md.push_str("\n## 最近关闭\n\n");
    if r.recently_closed.is_empty() {
        md.push_str("（无）\n");
    }
    for c in &r.recently_closed {
        md.push_str(&format!("- **{}** {}：{}\n", c.key, c.title, c.conclusion));
    }
    md.push_str("\n## 未关闭的遗留项\n\n");
    if r.open_items.is_empty() {
        md.push_str("（无）\n");
    }
    for o in &r.open_items {
        md.push_str(&format!("- {}（{} {}）\n", o.item, o.issue_key, o.doc_id));
    }
    md.push_str("\n## 最近一次验收\n\n");
    match &r.acceptance {
        Some(a) => md.push_str(&format!(
            "- {} `{}`：{}{}{}（{}）{}\n",
            a.issue_key,
            a.run_id,
            a.status,
            match a.unproven {
                Some(n) if n > 0 && a.status == "passed" =>
                    format!("，按项目策略放行，{n} 条子句没有证明"),
                _ => String::new(),
            },
            if a.misfits.is_empty() {
                String::new()
            } else {
                let why: Vec<&str> = a.misfits.iter().map(|m| m.text.as_str()).collect();
                format!("，证据不适用于现在：{}", why.join("；"))
            },
            a.detail,
            a.evidence
                .as_deref()
                .map(|e| format!("，证据 `{e}`"))
                .unwrap_or_default()
        )),
        None => md.push_str("（无）\n"),
    }
    md
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conclusion_prefers_summary_then_conclusion_section() {
        let doc = "# t\n\n## Summary\n\n> note\nfirst line\nsecond\n\n## Other\n";
        assert_eq!(conclusion_of(doc).as_deref(), Some("first line"));
        let doc = "# t\n## 结论\n\n结论一句话\n";
        assert_eq!(conclusion_of(doc).as_deref(), Some("结论一句话"));
        assert_eq!(conclusion_of("# t\n"), None);
    }

    #[test]
    fn open_items_skip_none_and_stop_at_the_list_end() {
        let doc = "```yaml\nevidence:\n  check: unit\nopen_items:\n  - 发布说明: 维护者\n  - none: 无\n  - 文档迁移: Issue 9\n```\nopen_items:\n  - none\n";
        assert_eq!(
            open_items_of(doc),
            vec!["发布说明: 维护者", "文档迁移: Issue 9"]
        );
    }
}
