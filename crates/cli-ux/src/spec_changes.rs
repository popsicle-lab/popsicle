//! `popsicle product changes`: what a product's requirements promise
//! differently between two commits, as text for a pull request (PDR-018).
//! intent-lang decides the direction of every change; this groups and words it.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;
use storage::WorkspaceError;

use crate::intent_artifacts::{tool_of, version_of};
use crate::project_config::AgentLanguage;

/// What to compare. `head: None` is the working tree.
pub struct Comparison<'a> {
    pub root: &'a Path,
    pub product: &'a str,
    pub base: &'a str,
    pub head: Option<&'a str>,
}

struct TempDir(PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn io(e: impl std::fmt::Display) -> WorkspaceError {
    WorkspaceError::Io(e.to_string())
}

fn git(root: &Path, args: &[&str]) -> Result<Vec<u8>, WorkspaceError> {
    let out = Command::new("git")
        .args(args)
        .current_dir(root)
        .output()
        .map_err(io)?;
    if out.status.success() {
        Ok(out.stdout)
    } else {
        Err(WorkspaceError::InvalidState(format!(
            "spec-changes:git {}: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        )))
    }
}

/// Copy every product's `.intent` files at `rev` below `to`: requirements may
/// import another product's concepts.
fn export(root: &Path, products: &str, rev: Option<&str>, to: &Path) -> Result<(), WorkspaceError> {
    // `-z`: paths with non-ASCII names stay as they are.
    let listed = match rev {
        Some(rev) => git(
            root,
            &["ls-tree", "-r", "-z", "--name-only", rev, "--", products],
        )?,
        None => git(
            root,
            &[
                "ls-files",
                "-z",
                "--cached",
                "--others",
                "--exclude-standard",
                "--",
                products,
            ],
        )?,
    };
    for path in String::from_utf8_lossy(&listed).split('\0') {
        if !path.ends_with(".intent") {
            continue;
        }
        let bytes = match rev {
            Some(rev) => git(root, &["show", &format!("{rev}:{path}")])?,
            // Listed but deleted in the working tree.
            None => match std::fs::read(root.join(path)) {
                Ok(bytes) => bytes,
                Err(_) => continue,
            },
        };
        let target = to.join(path);
        std::fs::create_dir_all(target.parent().unwrap_or(to)).map_err(io)?;
        std::fs::write(target, bytes).map_err(io)?;
    }
    Ok(())
}

/// The `intent.impact` artifact of the comparison.
pub fn impact(c: &Comparison) -> Result<Value, WorkspaceError> {
    let products = crate::project_config::products_dir_path(c.root);
    let products = products
        .strip_prefix(c.root)
        .unwrap_or(&products)
        .to_string_lossy()
        .into_owned();
    let tmp = TempDir(std::env::temp_dir().join(format!(
        "popsicle-spec-{}-{}",
        std::process::id(),
        ulid::Ulid::generate()
    )));
    let side = |name: &str, rev: Option<&str>| -> Result<String, WorkspaceError> {
        let dir = tmp.0.join(name);
        export(c.root, &products, rev, &dir)?;
        // A product new on one side is compared with nothing.
        let intents = dir.join(&products).join(c.product).join("intents");
        std::fs::create_dir_all(&intents).map_err(io)?;
        Ok(intents.display().to_string())
    };
    let (old, new) = (side("old", Some(c.base))?, side("new", c.head)?);
    let (_, artifact) = crate::intent_cli::run_json(c.root, &["impact", &old, &new])?;
    if artifact["kind"] == "intent.error" {
        return Err(WorkspaceError::InvalidState(format!(
            "spec-changes:{} could not compare the requirements: {}. Comparing directories needs an intent-lang that writes intent.impact version 2",
            tool_of(&artifact),
            artifact["diagnostics"][0]["message"]
                .as_str()
                .unwrap_or("no reason given")
                .replace(&tmp.0.display().to_string(), "")
        )));
    }
    version_of(&artifact, "intent.impact")
        .map_err(|e| WorkspaceError::InvalidState(format!("spec-changes:{e}")))?;
    Ok(artifact)
}

/// Section titles and phrases, English then Chinese.
struct Words(bool);

impl Words {
    fn pick(&self, en: &'static str, zh: &'static str) -> &'static str {
        if self.0 {
            zh
        } else {
            en
        }
    }

    fn reason(&self, code: &str) -> &'static str {
        match code {
            "fields-changed" => self.pick(
                "the old clauses use state that no longer exists",
                "旧规则用到的状态已不存在",
            ),
            "type-changed" => self.pick("the type of a state changed", "状态的类型变了"),
            "enum-values-changed" => self.pick("enum values changed", "枚举值变了"),
            "no-common-state" => self.pick(
                "no state satisfies both old and new preconditions",
                "没有状态同时满足新旧前提",
            ),
            "solver-limit" => self.pick("the solver gave no answer in time", "求解器没有给出答案"),
            "unsupported" => self.pick(
                "not supported by the solver encoding",
                "求解器不支持这种写法",
            ),
            _ => self.pick("no comparison possible", "无法比较"),
        }
    }
}

/// `a.balance = -1`, or `p.audited' = false` for values after the operation.
fn example(states: &Value) -> Option<String> {
    let parts: Vec<String> = states
        .as_array()?
        .iter()
        .flat_map(|s| {
            let path = s["path"].as_str().unwrap_or("?");
            let value =
                |key: &str, mark: &str| s[key].as_str().map(|v| format!("`{path}{mark} = {v}`"));
            [value("pre", ""), value("post", "'")]
        })
        .flatten()
        .collect();
    (!parts.is_empty()).then(|| parts.join(", "))
}

fn strings(v: &Value) -> Vec<&str> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect()
}

fn is_operation(change: &Value) -> bool {
    matches!(
        change["decl_kind"].as_str(),
        Some("intent" | "safety" | "theorem")
    )
}

/// One difference, in words.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Change {
    pub name: String,
    pub file: String,
    pub text: String,
    pub goals: Vec<String>,
}

/// The differences by what they mean for whoever relies on the product.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct Groups {
    pub refuses: Vec<Change>,
    pub weaker: Vec<Change>,
    pub undetermined: Vec<Change>,
    pub accepts: Vec<Change>,
    pub stronger: Vec<Change>,
    pub reworded: Vec<Change>,
    pub other: Vec<Change>,
}

impl Groups {
    fn operations(&self) -> usize {
        [
            &self.refuses,
            &self.weaker,
            &self.undetermined,
            &self.accepts,
            &self.stronger,
        ]
        .iter()
        .map(|g| g.len())
        .sum()
    }
}

/// `cli-ux/map#GroupSpecChanges`: a change can be in several groups, and
/// every change is in one.
pub fn groups(artifact: &Value, language: AgentLanguage) -> Groups {
    let w = Words(language == AgentLanguage::ZhCn);
    let diff = &artifact["diff"];
    let changes: Vec<&Value> = diff["changes"].as_array().into_iter().flatten().collect();
    let mut out = Groups::default();

    for c in &changes {
        let entry = |text: String| Change {
            name: c["name"].as_str().unwrap_or("?").into(),
            file: c["file"].as_str().unwrap_or_default().into(),
            text,
            goals: strings(&c["goals"])
                .into_iter()
                .map(str::to_string)
                .collect(),
        };
        if !is_operation(c) {
            let what = match c["kind"].as_str() {
                Some("added") => w.pick("added", "新增"),
                Some("removed") => w.pick("removed", "删除"),
                _ => w.pick("changed", "修改"),
            };
            let mut details = strings(&c["details"]);
            if c["decl_kind"] == "goal" {
                // Its reasons and measures are prose; the rules are the change.
                details.retain(|d| d[1..].trim_start().starts_with("realized_by"));
            }
            let details = if details.is_empty() {
                String::new()
            } else {
                format!(": {}", details.join("; "))
            };
            out.other.push(entry(format!(
                "{what} {}{details}",
                c["decl_kind"].as_str().unwrap_or("?")
            )));
            continue;
        }
        match c["kind"].as_str() {
            Some("added") => {
                out.stronger
                    .push(entry(w.pick("new rule", "新增规则").into()));
                continue;
            }
            Some("removed") => {
                out.weaker
                    .push(entry(w.pick("rule removed", "规则已删除").into()));
                continue;
            }
            _ => {}
        }
        let (pre, post) = (&c["precondition"], &c["postcondition"]);
        let with_example = |text: &str, states: &Value| match example(states) {
            Some(e) => format!("{text}, {} {e}", w.pick("e.g.", "例如")),
            None => text.to_string(),
        };
        let undetermined = |part: &Value, what: &str| {
            let reason = &part["reason"];
            let detail = reason["message"]
                .as_str()
                .map_or(String::new(), |m| format!(" ({m})"));
            format!(
                "{what} — {}{detail}",
                w.reason(reason["code"].as_str().unwrap_or_default())
            )
        };
        let listed = out.operations();
        let direction = |part: &Value| {
            part["direction"]
                .as_str()
                .unwrap_or("undetermined")
                .to_string()
        };
        let (pre_dir, post_dir) = (direction(pre), direction(post));
        if matches!(&*pre_dir, "tighter" | "mixed") {
            let text = w.pick("no longer accepts some calls", "不再接受一部分调用");
            out.refuses
                .push(entry(with_example(text, &pre["excluded"])));
        }
        if matches!(&*pre_dir, "looser" | "mixed") {
            let text = w.pick("accepts more calls", "接受更多调用");
            out.accepts
                .push(entry(with_example(text, &pre["admitted"])));
        }
        if matches!(&*post_dir, "weaker" | "mixed") {
            let text = w.pick("allows outcomes it ruled out", "允许原来不允许的结果");
            out.weaker
                .push(entry(with_example(text, &post["admitted"])));
        }
        if matches!(&*post_dir, "stronger" | "mixed") {
            let text = w.pick("rules out outcomes it allowed", "不再允许一部分结果");
            out.stronger
                .push(entry(with_example(text, &post["excluded"])));
        }
        for (dir, part, what) in [
            (&pre_dir, pre, w.pick("precondition", "前提")),
            (&post_dir, post, w.pick("outcome", "结果")),
        ] {
            let known = [
                "unchanged",
                "equivalent",
                "tighter",
                "looser",
                "stronger",
                "weaker",
                "mixed",
            ];
            if !known.contains(&dir.as_str()) {
                out.undetermined.push(entry(undetermined(part, what)));
            }
        }
        let ids = |v: &Value| {
            strings(v)
                .iter()
                .map(|s| format!("`{s}`"))
                .collect::<Vec<_>>()
                .join(", ")
        };
        for (key, list, text) in [
            (
                "removed",
                &mut out.weaker,
                w.pick("no longer has to be refused", "不再要求拒绝"),
            ),
            (
                "added",
                &mut out.stronger,
                w.pick("now has to be refused", "现在要求拒绝"),
            ),
        ] {
            if !strings(&c["reject"][key]).is_empty() {
                list.push(entry(format!("{} {text}", ids(&c["reject"][key]))));
            }
        }
        let free = &c["frame"]["unconstrained"];
        if !strings(free).is_empty() {
            let text = w.pick(
                "may now be changed, and nothing says how",
                "现在可以改动，且没有规则约束改成什么",
            );
            out.weaker.push(entry(format!("{} {text}", ids(free))));
        }
        let now = out.operations();
        if now == listed {
            out.reworded.push(entry(String::new()));
        }
    }
    out
}

/// The comparison as Markdown. `from` and `to` name the compared versions;
/// `to: None` is the working tree.
pub fn markdown(
    artifact: &Value,
    product: &str,
    from: &str,
    to: Option<&str>,
    language: AgentLanguage,
) -> String {
    let w = Words(language == AgentLanguage::ZhCn);
    let diff = &artifact["diff"];
    let groups = groups(artifact, language);

    let mut out = format!(
        "## {}`{product}`\n\n`{from}` → {}\n",
        w.pick("Requirement changes: ", "规格变更："),
        to.map_or_else(
            || w.pick("working tree", "当前工作区").to_string(),
            |to| format!("`{to}`")
        )
    );
    if diff["changes"].as_array().is_none_or(Vec::is_empty) {
        let _ = writeln!(out, "\n{}", w.pick("No changes.", "没有变化。"));
    }
    let goals = strings(&artifact["affected_goals"]);
    if !goals.is_empty() {
        let _ = writeln!(
            out,
            "\n{} {}",
            w.pick("**Affected goals:**", "**受影响的目标：**"),
            goals.join(w.pick("; ", "；"))
        );
    }
    let mut section = |title: &str, items: &[String]| {
        if !items.is_empty() {
            let _ = writeln!(out, "\n### {title}\n");
            for item in items {
                let _ = writeln!(out, "- {item}");
            }
        }
    };
    let lines = |changes: &[Change]| -> Vec<String> {
        let line = |c: &Change| match c.text.as_str() {
            "" => format!("`{}`", c.name),
            text => format!("`{}`: {text}", c.name),
        };
        changes.iter().map(line).collect()
    };
    section(
        w.pick(
            "May refuse calls that used to succeed",
            "可能拒绝原来接受的调用",
        ),
        &lines(&groups.refuses),
    );
    section(w.pick("Promises less", "保证减弱"), &lines(&groups.weaker));
    section(
        w.pick("Could not be determined", "判断不了"),
        &lines(&groups.undetermined),
    );
    section(
        w.pick("Accepts more", "接受范围变大"),
        &lines(&groups.accepts),
    );
    section(
        w.pick("Promises more", "保证增强"),
        &lines(&groups.stronger),
    );
    section(
        w.pick("Reworded, same meaning", "只换写法，含义没变"),
        &lines(&groups.reworded),
    );
    section(
        w.pick("Other declarations", "其他声明"),
        &lines(&groups.other),
    );
    let renames: Vec<String> = diff["assumed_renames"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|r| {
            format!(
                "`{}`: `{}` → `{}`",
                r["enum"].as_str().unwrap_or("?"),
                r["from"].as_str().unwrap_or("?"),
                r["to"].as_str().unwrap_or("?")
            )
        })
        .collect();
    section(
        w.pick("Assumed to be renamed", "按改名处理的枚举值（假设）"),
        &renames,
    );
    let _ = writeln!(
        out,
        "\n<sub>{} {}</sub>",
        w.pick("Compared by", "对比工具"),
        tool_of(artifact)
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Value {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/intent/impact.json"
        );
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    /// Items of the section titled `title`.
    fn items(md: &str, title: &str) -> Vec<String> {
        md.split("\n### ")
            .find(|s| s.starts_with(title))
            .map(|s| {
                s.lines()
                    .filter_map(|l| l.strip_prefix("- "))
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// `cli-ux/artifacts#DescribeSpecChanges`: every tightened and every
    /// undetermined operation is listed.
    #[test]
    fn every_tightened_and_undetermined_operation_is_listed() {
        let artifact = fixture();
        let md = markdown(&artifact, "bank", "a", Some("b"), AgentLanguage::En);
        let count = |part: &str, direction: &str| {
            artifact["diff"]["summary"]["operations"][part][direction]
                .as_u64()
                .unwrap() as usize
        };
        let refused = items(&md, "May refuse calls");
        assert_eq!(
            refused.len(),
            count("precondition", "tighter") + count("precondition", "mixed")
        );
        assert!(refused[0].starts_with("`Withdraw`"), "{refused:?}");
        assert!(refused[0].contains("a.balance = "), "{refused:?}");
        let unknown = items(&md, "Could not be determined");
        assert_eq!(
            unknown.len(),
            count("precondition", "undetermined") + count("postcondition", "undetermined")
        );
        assert!(unknown[0].contains("a.score"), "{unknown:?}");
        assert!(items(&md, "Promises less")
            .iter()
            .any(|i| i.contains("`Freeze`: rule removed")));
        assert!(md.contains("**Affected goals:** 余额不透支"), "{md}");
        assert!(md.contains("intent 0.5.0"), "{md}");
    }

    #[test]
    fn every_changed_declaration_appears() {
        let artifact = fixture();
        for language in [AgentLanguage::En, AgentLanguage::ZhCn] {
            let md = markdown(&artifact, "bank", "a", Some("b"), language);
            for c in artifact["diff"]["changes"].as_array().unwrap() {
                let name = format!("`{}`", c["name"].as_str().unwrap());
                assert!(md.contains(&name), "{name} missing:\n{md}");
            }
        }
    }

    #[test]
    fn a_direction_this_version_does_not_know_is_undetermined_not_ignored() {
        let mut artifact = fixture();
        for c in artifact["diff"]["changes"].as_array_mut().unwrap() {
            if c["name"] == "Withdraw" {
                c["precondition"]["direction"] = "sideways".into();
            }
        }
        let md = markdown(&artifact, "bank", "a", Some("b"), AgentLanguage::En);
        assert!(items(&md, "Could not be determined")
            .iter()
            .any(|i| i.starts_with("`Withdraw`")));
    }
}
