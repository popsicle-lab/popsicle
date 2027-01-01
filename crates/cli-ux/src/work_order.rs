//! The terminal form of `pipeline next` (PDR-021): one text an agent or a
//! person can work from without opening any other file.

use std::fmt::Write as _;

use serde_json::Value;

use crate::CommandResponse;

pub fn text(response: &CommandResponse) -> Option<String> {
    let plain = |k: &str| response.fields.get(k).map(String::as_str).unwrap_or("");
    let field = |k: &str| -> Option<Value> { serde_json::from_str(response.fields.get(k)?).ok() };
    let s = |v: &Value| v.as_str().unwrap_or("").to_string();
    let list = |v: &Value| -> Vec<Value> { v.as_array().cloned().unwrap_or_default() };
    let joined = |v: &Value| -> String {
        let all: Vec<String> = list(v).iter().map(s).collect();
        all.join(", ")
    };
    let (goal, bounds, pack) = (field("goal")?, field("bounds")?, field("pack")?);
    let mut out = String::new();
    let _ = writeln!(
        out,
        "# {} {}: stage {}\n\n{}\n\nstage: {}\nrun: {}\npack: {}@{}",
        s(&goal["issue"]),
        s(&goal["title"]),
        plain("stage"),
        plain("stage_description"),
        plain("stage"),
        plain("run_id"),
        s(&pack["name"]),
        s(&pack["version"]),
    );
    for key in [
        "worktree_path",
        "branch",
        "claimed_by_label",
        "rebase_required",
    ] {
        if !plain(key).is_empty() {
            let _ = writeln!(out, "{key}: {}", plain(key));
        }
    }
    let _ = writeln!(out, "\n## Goal\n\n{}", s(&goal["description"]));
    for t in list(&goal["tasks"]) {
        let title = t["title"].as_str().or(t["proposed"].as_str());
        let _ = writeln!(out, "- {} {}", s(&t["task_id"]), title.unwrap_or(""));
    }
    let _ = writeln!(out, "\n## Bounds\n");
    if !list(&bounds["may_change"]).is_empty() {
        let _ = writeln!(out, "- may change: {}", joined(&bounds["may_change"]));
    }
    if !list(&bounds["may_not_change"]).is_empty() {
        let _ = writeln!(
            out,
            "- may not change: {} ({})",
            joined(&bounds["may_not_change"]),
            s(&bounds["reason"])
        );
    }
    let upstream = list(&field("upstream_documents")?);
    if !upstream.is_empty() {
        out.push_str("\n## From earlier stages\n\n");
        for d in upstream {
            let _ = writeln!(out, "- {} {}", s(&d["skill"]), s(&d["path"]));
        }
    }
    let gates = list(&field("gates")?);
    if !gates.is_empty() {
        out.push_str("\n## Checks on completion\n\n");
        for g in gates {
            let what = g["check"]
                .as_str()
                .map_or_else(|| g.to_string(), str::to_string);
            let how = if g["unbound"] == true {
                "not bound in .popsicle/project.yaml".to_string()
            } else if g["skip"].is_string() {
                format!("skipped: {}", s(&g["skip"]))
            } else {
                s(&g["run"])
            };
            let _ = writeln!(out, "- {what}: {how}");
        }
    }
    for (title, key) in [("Notes", "notes"), ("Project progress", "context")] {
        if !plain(key).is_empty() {
            let _ = writeln!(out, "\n## {title}\n\n{}", plain(key));
        }
    }
    for skill in list(&field("skills")?) {
        let _ = writeln!(out, "\n## Instructions: {}\n", s(&skill["name"]));
        for t in list(&skill["templates"]) {
            if !list(&t["lands_at"]).is_empty() {
                let _ = writeln!(
                    out,
                    "- write the {} to {}",
                    s(&t["artifact"]),
                    joined(&t["lands_at"])
                );
            }
        }
        if !list(&skill["readable"]).is_empty() {
            let _ = writeln!(
                out,
                "- more to read with `popsicle pipeline read --run {} --skill {} --doc <file>`: {}",
                plain("run_id"),
                s(&skill["name"]),
                joined(&skill["readable"])
            );
        }
        let _ = writeln!(out, "\n{}", s(&skill["instructions"]));
        if skill["instructions_complete"] == false {
            let _ = writeln!(
                out,
                "(The instructions go on: `popsicle pipeline read --run {} --skill {} --section <title>`, sections: {})",
                plain("run_id"),
                s(&skill["name"]),
                joined(&skill["sections"])
            );
        }
    }
    out.push_str("\n## Hand in\n\n");
    for (i, step) in list(&field("deliver")?).iter().enumerate() {
        let _ = writeln!(out, "{}. {}", i + 1, s(step));
    }
    if let Some(next) = &response.next_step {
        let _ = writeln!(out, "\nnext: {next}");
    }
    Some(out)
}

/// Records in a response: a list with one line each, or the topic of an issue.
pub fn rows(key: &str, value: &str) -> Option<String> {
    if key == "topic" {
        let topic: Value = serde_json::from_str(value).ok()?;
        return Some(format!(
            "{} {}",
            topic["id"].as_str()?,
            topic["title"].as_str()?
        ));
    }
    if !matches!(key, "issues" | "tasks" | "runs" | "docs" | "projects") {
        return None;
    }
    let list: Vec<serde_json::Map<String, Value>> = serde_json::from_str(value).ok()?;
    let mut out = String::new();
    for row in list {
        let cells: Vec<String> = row
            .iter()
            .filter(|(_, v)| !v.is_null())
            .map(|(k, v)| match v.as_str() {
                Some(text) => format!("{k}={text}"),
                None => format!("{k}={v}"),
            })
            .collect();
        let _ = write!(out, "\n  {}", cells.join("  "));
    }
    Some(out)
}
