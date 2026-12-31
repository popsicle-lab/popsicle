//! Records two machines may change at once: topics, issue order, questions
//! (PDR-029).
//!
//! What only one side changed is taken from it. Members of a list are told
//! apart by what they are about, so two additions are both kept. The same
//! thing changed to two different values is a clash: a person decides.

use serde_json::{Map, Value};

/// Below the state directory.
const RECORDS: [&str; 3] = [
    "artifacts/_topics/",
    "artifacts/_deps/",
    "artifacts/_decisions/",
];

/// Why two versions do not become one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotMerged {
    /// Not a record that is merged.
    Whole,
    /// At most one side changed it.
    OneSided,
    /// Both sides changed this to different things.
    Clash(String),
}

/// Whether `path` is a record that is merged by content.
pub fn is_record(path: &str) -> bool {
    path.ends_with(".json") && RECORDS.iter().any(|r| path.starts_with(r))
}

/// `mine` and `theirs`, both changed since `base`, as one. An empty `base`:
/// both sides made it.
pub fn merge(path: &str, base: &[u8], mine: &[u8], theirs: &[u8]) -> Result<Vec<u8>, NotMerged> {
    if !is_record(path) {
        return Err(NotMerged::Whole);
    }
    let read = |bytes: &[u8]| serde_json::from_slice::<Value>(bytes).ok();
    let base = match base {
        [] => None,
        bytes => Some(read(bytes).ok_or(NotMerged::Whole)?),
    };
    let (Some(mine), Some(theirs)) = (read(mine), read(theirs)) else {
        return Err(NotMerged::Whole);
    };
    if base.as_ref() == Some(&mine) || base.as_ref() == Some(&theirs) {
        return Err(NotMerged::OneSided);
    }
    let merged = value(base.as_ref(), Some(&mine), Some(&theirs), "").map_err(NotMerged::Clash)?;
    let merged = merged.ok_or(NotMerged::Whole)?;
    // Closing a topic says that its members are done; it was not said of one
    // that joined meanwhile.
    if merged["closed"] == true && mine["members"] != theirs["members"] {
        return Err(NotMerged::Clash("closed".into()));
    }
    serde_json::to_vec_pretty(&merged).map_err(|_| NotMerged::Whole)
}

/// `None` stands for not being there. The error names what clashes.
fn value(
    base: Option<&Value>,
    mine: Option<&Value>,
    theirs: Option<&Value>,
    at: &str,
) -> Result<Option<Value>, String> {
    if mine == theirs || theirs == base {
        return Ok(mine.cloned());
    }
    if mine == base {
        return Ok(theirs.cloned());
    }
    match (mine, theirs) {
        (Some(Value::Object(m)), Some(Value::Object(t))) => {
            let none = Map::new();
            let b = base.and_then(Value::as_object).unwrap_or(&none);
            let mut out = Map::new();
            for key in t.keys().chain(m.keys().filter(|k| !t.contains_key(*k))) {
                let at = format!("{at}{}{key}", if at.is_empty() { "" } else { "." });
                if let Some(v) = value(b.get(key), m.get(key), t.get(key), &at)? {
                    out.insert(key.clone(), v);
                }
            }
            Ok(Some(Value::Object(out)))
        }
        (Some(Value::Array(m)), Some(Value::Array(t))) => {
            let b = base.and_then(Value::as_array).map_or(&[][..], |b| b);
            list(b, m, t, at).map(|l| Some(Value::Array(l)))
        }
        _ => Err(at.to_string()),
    }
}

/// What an element of a list is about.
fn about(v: &Value) -> Option<String> {
    match v {
        Value::Object(o) => ["issue", "id"]
            .iter()
            .find_map(|k| o.get(*k)?.as_str())
            .map(str::to_string),
        Value::Array(_) => None,
        scalar => Some(scalar.to_string()),
    }
}

/// Their order, then what only this side has.
fn list(base: &[Value], mine: &[Value], theirs: &[Value], at: &str) -> Result<Vec<Value>, String> {
    let named = |l: &[Value]| -> Result<Vec<(String, Value)>, String> {
        let all: Vec<_> = l
            .iter()
            .map(|v| about(v).map(|n| (n, v.clone())).ok_or(at.to_string()))
            .collect::<Result<_, _>>()?;
        let mut names: Vec<_> = all.iter().map(|(n, _)| n).collect();
        names.sort();
        names.dedup();
        match names.len() == all.len() {
            true => Ok(all),
            false => Err(at.to_string()),
        }
    };
    let (base, mine, theirs) = (named(base)?, named(mine)?, named(theirs)?);
    let get =
        |l: &[(String, Value)], n: &str| l.iter().find(|(k, _)| k == n).map(|(_, v)| v.clone());
    let mut out = Vec::new();
    let only_mine = mine.iter().filter(|(n, _)| get(&theirs, n).is_none());
    for (n, _) in theirs.iter().chain(only_mine) {
        let (b, m, t) = (get(&base, n), get(&mine, n), get(&theirs, n));
        let at = format!("{at}[{n}]");
        out.extend(value(b.as_ref(), m.as_ref(), t.as_ref(), &at)?);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn try_merge(path: &str, base: Value, mine: Value, theirs: Value) -> Result<Value, NotMerged> {
        let bytes = |v: Value| v.to_string().into_bytes();
        let base = if base.is_null() { vec![] } else { bytes(base) };
        merge(path, &base, &bytes(mine), &bytes(theirs))
            .map(|m| serde_json::from_slice(&m).unwrap())
    }

    const TOPIC: &str = "artifacts/_topics/t-1.json";

    #[test]
    fn changes_to_different_things_are_all_kept() {
        let base =
            json!({"title": "a", "closed": false, "members": [{"issue": "P-1"}, {"issue": "P-2"}]});
        let mine = json!({"title": "a", "closed": false, "place": {"path": "/x"},
            "members": [{"issue": "P-1", "alone": true}, {"issue": "P-2"}, {"issue": "P-3"}]});
        let theirs =
            json!({"title": "b", "closed": false, "members": [{"issue": "P-1"}, {"issue": "P-4"}]});
        assert_eq!(
            try_merge(TOPIC, base, mine, theirs).unwrap(),
            json!({"title": "b", "closed": false, "place": {"path": "/x"},
                "members": [{"issue": "P-1", "alone": true}, {"issue": "P-4"}, {"issue": "P-3"}]})
        );
    }

    #[test]
    fn dependencies_both_sides_wrote_first_are_joined() {
        let deps = "artifacts/_deps/P-3.json";
        let merged = try_merge(deps, Value::Null, json!(["P-1"]), json!(["P-2"]));
        assert_eq!(merged.unwrap(), json!(["P-2", "P-1"]));
        let merged = try_merge(
            deps,
            json!(["P-1", "P-2"]),
            json!(["P-2"]),
            json!(["P-1", "P-2", "P-4"]),
        );
        assert_eq!(
            merged.unwrap(),
            json!(["P-2", "P-4"]),
            "a removal is a change"
        );
    }

    #[test]
    fn what_only_a_person_can_decide_is_a_clash() {
        let clash = |base, mine, theirs| match try_merge(TOPIC, base, mine, theirs) {
            Err(NotMerged::Clash(at)) => at,
            other => panic!("{other:?}"),
        };
        let title = |t: &str| json!({"title": t});
        assert_eq!(clash(title("a"), title("b"), title("c")), "title");
        let members = |m: Value| json!({"members": m});
        assert_eq!(
            clash(
                members(json!([{"issue": "P-1", "alone": false}])),
                members(json!([])),
                members(json!([{"issue": "P-1", "alone": true}])),
            ),
            "members[P-1]",
            "removed here, changed there"
        );
        assert_eq!(
            clash(
                json!({"closed": false, "members": [{"issue": "P-1"}]}),
                json!({"closed": true, "members": [{"issue": "P-1"}]}),
                json!({"closed": false, "members": [{"issue": "P-1"}, {"issue": "P-2"}]}),
            ),
            "closed"
        );
        let decided = |choice: u32| json!({"standing": "decided", "choice": choice});
        assert_eq!(
            clash(json!({"standing": "asked"}), decided(1), decided(2)),
            "choice"
        );
    }

    #[test]
    fn other_files_and_one_sided_changes_are_not_merged() {
        let v = |n: u32| json!({ "n": n });
        for path in [
            "artifacts/01R/doc.json",
            "artifacts/_topics/t.md",
            "runs/r.evidence.json",
        ] {
            assert_eq!(
                try_merge(path, v(1), v(2), v(3)),
                Err(NotMerged::Whole),
                "{path}"
            );
        }
        assert_eq!(try_merge(TOPIC, v(1), v(1), v(2)), Err(NotMerged::OneSided));
        assert_eq!(try_merge(TOPIC, v(1), v(2), v(1)), Err(NotMerged::OneSided));
        assert_eq!(merge(TOPIC, b"{}", b"{", b"[]"), Err(NotMerged::Whole));
    }
}
