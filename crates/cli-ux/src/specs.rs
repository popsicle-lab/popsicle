//! Finding things in the requirements, and the decisions they come from
//! (PDR-031): one search over rules, promises, tasks and decision records of
//! every product, and the records a source such as `PDR-018` stands for.

use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::Value;
use storage::WorkspaceError;

use crate::product_map::{items, rules_of, symbols, text};

/// What a hit is; in this order where nothing else tells them apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Rule,
    Promise,
    Task,
    Decision,
}

#[derive(Debug, Clone, Serialize)]
pub struct Entry {
    pub kind: Kind,
    /// Empty for what belongs to every product.
    pub product: String,
    /// A rule's or a record's id, a promise's first rule, a task's id.
    pub id: String,
    pub name: String,
    /// What it says, in a sentence.
    pub about: String,
    #[serde(skip)]
    words: String,
}

impl Entry {
    /// How far a match is from what one typed: its name, what it says, or only
    /// somewhere in its text.
    fn distance(&self, query: &str, words: &[&str]) -> u8 {
        let has = |said: &str| {
            let said = said.to_lowercase();
            words.iter().all(|w| said.contains(w))
        };
        let (id, name) = (self.id.to_lowercase(), self.name.to_lowercase());
        match () {
            () if name == query.trim() || id == query.trim() => 0,
            () if has(&name) => 1,
            () if has(&format!("{id} {name} {}", self.about)) => 2,
            () => 3,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Found {
    pub hits: Vec<Entry>,
    /// Matches that are not in `hits`.
    pub more: usize,
    /// Products whose requirements could not be read, and why.
    pub unread: Vec<(String, String)>,
}

/// A decision record: what its head says.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Record {
    pub id: String,
    pub title: String,
    pub status: String,
    pub date: String,
    /// Empty for decisions about every product.
    pub product: String,
    /// Relative to the checkout.
    pub file: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct RecordFull {
    #[serde(flatten)]
    pub record: Record,
    pub body: String,
}

fn entry(kind: Kind, product: &str, id: String, name: String, about: String, more: &str) -> Entry {
    let words = format!("{id} {name} {about} {more}").to_lowercase();
    Entry {
        kind,
        product: product.into(),
        id,
        name,
        about,
        words,
    }
}

/// `PDR-018` of `PDR-018-intent-artifacts-and-spec-changes.md`.
fn record_id(stem: &str) -> Option<String> {
    let mut parts = stem.splitn(3, '-');
    let (kind, number) = (parts.next()?, parts.next()?);
    let named = kind.ends_with("DR") && number.chars().all(|c| c.is_ascii_digit());
    (named && !number.is_empty()).then(|| format!("{kind}-{number}"))
}

fn read_records(root: &Path, dir: &Path, product: &str) -> Vec<(Record, String)> {
    let files = |dir: &Path| -> Vec<PathBuf> {
        fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .collect()
    };
    let mut out: Vec<(Record, String)> = files(dir)
        .iter()
        .flat_map(|kind| files(kind))
        .filter(|p| p.extension().is_some_and(|x| x == "md"))
        .filter_map(|path| {
            let id = record_id(&path.file_stem()?.to_string_lossy())?;
            let body = fs::read_to_string(&path).ok()?;
            let said = |key: &str| {
                let head = format!("> **{key}**:");
                let line = body.lines().take(20).find_map(|l| l.strip_prefix(&head));
                line.unwrap_or_default().trim().to_string()
            };
            let heading = body.lines().find_map(|l| l.strip_prefix("# "));
            let heading = heading.unwrap_or_default();
            let title = heading.strip_prefix(&id).unwrap_or(heading);
            let title = title.trim_start_matches([' ', '·', ':', '：', '-', '—']);
            let record = Record {
                title: title.trim().into(),
                status: said("Status"),
                date: said("Date"),
                product: product.into(),
                file: path
                    .strip_prefix(root)
                    .unwrap_or(&path)
                    .display()
                    .to_string(),
                id,
            };
            Some((record, body))
        })
        .collect();
    out.sort_by(|(a, _), (b, _)| (&b.date, &b.id, &a.file).cmp(&(&a.date, &a.id, &b.file)));
    out
}

/// The records of a product and, with them, those about every product.
fn all_records(root: &Path, product: &str) -> Vec<(Record, String)> {
    let own = crate::project_config::products_dir_path(root).join(product);
    let mut out = read_records(root, &own.join("decisions"), product);
    out.extend(read_records(root, &root.join("docs/decisions"), ""));
    out
}

fn is_product(root: &Path, product: &str) -> Result<(), WorkspaceError> {
    // No product: what is decided for all of them.
    if product.is_empty()
        || crate::workspace_readers::list_products(root)?.contains(&product.to_string())
    {
        return Ok(());
    }
    Err(WorkspaceError::NotFound(format!("product {product}")))
}

/// The decision records of a product, newest first.
pub fn records(root: &Path, product: &str) -> Result<Vec<Record>, WorkspaceError> {
    is_product(root, product)?;
    Ok(all_records(root, product)
        .into_iter()
        .map(|(r, _)| r)
        .collect())
}

/// `cli-ux/map#OpenSource`: every record the source of a rule stands for. Two
/// records may have the same number; which one is meant is for a person to say.
pub fn open_source(
    root: &Path,
    product: &str,
    id: &str,
) -> Result<Vec<RecordFull>, WorkspaceError> {
    is_product(root, product)?;
    let found: Vec<RecordFull> = all_records(root, product)
        .into_iter()
        .filter(|(r, _)| r.id == id)
        .map(|(record, body)| RecordFull { record, body })
        .collect();
    if found.is_empty() {
        return Err(WorkspaceError::NotFound(format!(
            "decision record {id} of {product}"
        )));
    }
    Ok(found)
}

fn of_rules(product: &str, symbols: &Value) -> Vec<Entry> {
    let note = |rule: &Value, key: &str| {
        let found = items(rule, "annotations").find(|a| a["name"] == key);
        found.map(|a| text(&a["args"][0])).unwrap_or_default()
    };
    let rules = rules_of(symbols).map(|(_, file, rule)| {
        let clauses: Vec<String> = items(rule, "clauses")
            .chain(items(rule, "invariants"))
            .map(|c| {
                let said = c["written"].as_str().or(c["text"].as_str());
                format!("{} {}", text(&c["id"]), said.unwrap_or_default())
            })
            .collect();
        let name = text(&rule["name"]);
        let more = format!("{} {}", note(rule, "source"), clauses.join(" "));
        let id = format!("{file}#{name}");
        entry(Kind::Rule, product, id, name, note(rule, "doc"), &more)
    });
    let promises = items(symbols, "files").flat_map(|file| {
        items(file, "goals").map(|goal| {
            let first = items(goal, "realized_by").next().map(text);
            let of = first.and_then(|name| {
                rules_of(symbols)
                    .find(|(_, _, r)| text(&r["name"]) == name)
                    .map(|(_, file, _)| format!("{file}#{name}"))
            });
            entry(
                Kind::Promise,
                product,
                of.unwrap_or_default(),
                text(&goal["name"]),
                text(&goal["rationale"]),
                &text(&goal["measure"]),
            )
        })
    });
    rules.chain(promises).collect()
}

/// `cli-ux/map#FindInSpecs`: what contains every word of `query`, in every product.
pub fn find(root: &Path, query: &str, limit: usize) -> Result<Found, WorkspaceError> {
    let query = query.to_lowercase();
    let words: Vec<&str> = query.split_whitespace().collect();
    if words.is_empty() {
        return Err(WorkspaceError::InvalidState(
            "search:nothing to look for".into(),
        ));
    }
    let mut entries = Vec::new();
    let mut unread = Vec::new();
    let of_record = |(r, body): (Record, String)| {
        let product = r.product.clone();
        entry(Kind::Decision, &product, r.id, r.title, r.status, &body)
    };
    for product in crate::workspace_readers::list_products(root)? {
        if crate::intent_cli::product_intents_dir(root, &product).is_dir() {
            match symbols(root, &product) {
                Ok(s) => entries.extend(of_rules(&product, &s)),
                Err(e) => unread.push((product.clone(), e.to_string())),
            }
        }
        for t in crate::workspace_readers::scan_product_tasks(root, &product)?.nodes {
            entries.push(entry(
                Kind::Task,
                &product,
                t.task_id,
                t.title,
                String::new(),
                "",
            ));
        }
        let own = crate::project_config::products_dir_path(root).join(&product);
        entries.extend(
            read_records(root, &own.join("decisions"), &product)
                .into_iter()
                .map(of_record),
        );
    }
    entries.extend(
        read_records(root, &root.join("docs/decisions"), "")
            .into_iter()
            .map(of_record),
    );
    entries.retain(|e| words.iter().all(|w| e.words.contains(w)));
    // A stable sort: otherwise as they are written.
    entries.sort_by_cached_key(|e| (e.distance(&query, &words), e.kind));
    let more = entries.len().saturating_sub(limit);
    entries.truncate(limit);
    Ok(Found {
        hits: entries,
        more,
        unread,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_record_is_named_by_its_kind_and_number() {
        for (stem, id) in [
            ("PDR-018-intent-artifacts", Some("PDR-018")),
            ("CADR-001-dispatch", Some("CADR-001")),
            ("ADR-0042", Some("ADR-0042")),
            ("README", None),
            ("PDR-draft-x", None),
        ] {
            assert_eq!(record_id(stem).as_deref(), id, "{stem}");
        }
    }

    #[test]
    fn the_closest_match_comes_first() {
        let e = |name: &str, about: &str, more: &str| {
            entry(
                Kind::Rule,
                "p",
                format!("f#{name}"),
                name.into(),
                about.into(),
                more,
            )
        };
        let words = ["cancel"];
        let of = |e: Entry| e.distance("cancel", &words);
        assert_eq!(of(e("Cancel", "", "")), 0);
        assert_eq!(of(e("CancelJob", "", "")), 1);
        assert_eq!(of(e("EndJob", "cancel it", "")), 2);
        assert_eq!(of(e("EndJob", "", "j.canceled")), 3);
    }
}
