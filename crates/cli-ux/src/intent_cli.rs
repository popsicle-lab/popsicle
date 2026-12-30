//! The `intent` command-line tool, as popsicle uses it.
//!
//! popsicle does not parse `.intent` files. It runs `intent` and reads its
//! JSON artifacts (`intent.check_report`, `intent.symbols`); cross-file
//! references, goal claims and duplicate declarations are intent-lang's to
//! judge. This keeps popsicle independent of the requirement syntax.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;
use storage::WorkspaceError;

use crate::project_config::load_project_config;

/// Lowest `intent` version popsicle works with (directory checks, symbols).
pub const MIN_INTENT_VERSION: Version = (0, 3, 0);

/// (major, minor, patch).
pub type Version = (u32, u32, u32);

/// `$INTENT_BIN`, else `intent` on PATH, else `~/.local/bin/intent`.
pub fn intent_binary() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("INTENT_BIN")
        .map(PathBuf::from)
        .filter(|p| p.is_file())
    {
        return Some(p);
    }
    let on_path = std::env::var_os("PATH").and_then(|paths| {
        std::env::split_paths(&paths)
            .map(|d| d.join("intent"))
            .find(|p| p.is_file())
    });
    on_path.or_else(|| {
        std::env::var_os("HOME")
            .map(|h| PathBuf::from(h).join(".local/bin/intent"))
            .filter(|p| p.is_file())
    })
}

/// `0.3`, `0.3.1`, `v1.12.4` → (major, minor, patch); a missing patch is 0.
pub(crate) fn parse_version(s: &str) -> Option<Version> {
    let v = s.trim().trim_start_matches('v');
    let mut parts = v.split('.');
    let major = parts.next()?.trim().parse().ok()?;
    let minor = parts.next()?.trim().parse().ok()?;
    let patch = match parts.next() {
        Some(p) => p.trim().parse().ok()?,
        None => 0,
    };
    Some((major, minor, patch))
}

fn show(v: Version) -> String {
    format!("{}.{}.{}", v.0, v.1, v.2)
}

/// `intent --version` → (`0.3.1 (6bb57c8)`, (0, 3, 1)).
pub fn intent_version(bin: &Path) -> Option<(String, Version)> {
    let out = Command::new(bin).arg("--version").output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let version = text.strip_prefix("intent ").unwrap_or(&text).to_string();
    let parsed = parse_version(version.split_whitespace().next()?)?;
    Some((version, parsed))
}

/// The version the project requires (`intent.version`, e.g. `"0.3.1"`),
/// never below the minimum popsicle itself needs.
pub fn required_version(workspace_root: &Path) -> Version {
    load_project_config(workspace_root)
        .ok()
        .and_then(|c| c.intent.version)
        .and_then(|v| parse_version(&v))
        .map(|v| v.max(MIN_INTENT_VERSION))
        .unwrap_or(MIN_INTENT_VERSION)
}

/// A usable `intent`, or an actionable error naming the version problem.
pub fn require_intent(workspace_root: &Path) -> Result<PathBuf, WorkspaceError> {
    let bin = intent_binary().ok_or_else(|| {
        WorkspaceError::InvalidState(
            "intent-missing:intent-lang CLI not found on PATH or ~/.local/bin; install intent >= 0.3 (https://github.com/popsicle-lab/intent-lang/releases)".into(),
        )
    })?;
    let need = required_version(workspace_root);
    match intent_version(&bin) {
        Some((_, have)) if have >= need => Ok(bin),
        Some((text, _)) => Err(WorkspaceError::InvalidState(format!(
            "intent-version:{} is {text}, this project needs >= {}; upgrade intent-lang",
            bin.display(),
            show(need)
        ))),
        None => Err(WorkspaceError::InvalidState(format!(
            "intent-version:cannot read `{} --version`",
            bin.display()
        ))),
    }
}

/// Run `intent --format json <args>` in the workspace root; parse stdout.
/// Returns the exit code and the artifact.
pub fn run_json(workspace_root: &Path, args: &[&str]) -> Result<(i32, Value), WorkspaceError> {
    let bin = require_intent(workspace_root)?;
    let out = Command::new(&bin)
        .arg("--format")
        .arg("json")
        .args(args)
        .current_dir(workspace_root)
        .output()
        .map_err(|e| WorkspaceError::Io(format!("run {}: {e}", bin.display())))?;
    let value: Value = serde_json::from_slice(&out.stdout).map_err(|e| {
        WorkspaceError::InvalidState(format!(
            "intent-output:`intent {}` did not print JSON ({e}): {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    })?;
    Ok((out.status.code().unwrap_or(1), value))
}

/// Directory holding a product's requirements.
pub fn product_intents_dir(workspace_root: &Path, product: &str) -> PathBuf {
    crate::project_config::products_dir_path(workspace_root)
        .join(product)
        .join("intents")
}

/// Products that have an `intents/` directory, sorted.
pub fn products_with_intents(workspace_root: &Path) -> Vec<String> {
    let dir = crate::project_config::products_dir_path(workspace_root);
    let mut out: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().join("intents").is_dir())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    out.sort();
    out
}

/// A resolved `<product>/<domain>#<Intent>[/<clause>]` reference.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IntentRef {
    pub product: String,
    /// File path under `intents/` without `.intent` (`product`, `concepts/catalog`).
    pub domain: String,
    pub intent: String,
    pub clause: Option<String>,
}

impl IntentRef {
    /// Parse `<product>/<domain>#<Intent>[/<clause>]`.
    pub fn parse(reference: &str) -> Option<Self> {
        let (path, target) = reference.trim().split_once('#')?;
        let (product, domain) = path.split_once('/')?;
        let (intent, clause) = match target.split_once('/') {
            Some((i, c)) => (i, Some(c.to_string())),
            None => (target, None),
        };
        let ok = |s: &str| !s.is_empty() && !s.contains(char::is_whitespace);
        (ok(product) && ok(domain) && ok(intent) && clause.as_deref().is_none_or(ok)).then(|| {
            IntentRef {
                product: product.into(),
                domain: domain.trim_end_matches(".intent").into(),
                intent: intent.into(),
                clause,
            }
        })
    }
}

/// Check that `reference` names an intent (and clause) that exists, using
/// `intent symbols` on the product's requirements.
pub fn resolve_reference(
    workspace_root: &Path,
    reference: &str,
) -> Result<IntentRef, WorkspaceError> {
    let r = IntentRef::parse(reference).ok_or_else(|| {
        WorkspaceError::InvalidState(format!(
            "intent-ref:{reference}:expected `<product>/<domain>#<Intent>[/<clause>]`, e.g. `catalog/product#UpdateProduct/editor`"
        ))
    })?;
    let file = product_intents_dir(workspace_root, &r.product).join(format!("{}.intent", r.domain));
    if !file.is_file() {
        return Err(WorkspaceError::NotFound(format!(
            "intent-ref:{reference}:no file {}",
            file.display()
        )));
    }
    let rel = file
        .strip_prefix(workspace_root)
        .unwrap_or(&file)
        .to_string_lossy()
        .into_owned();
    let (_, symbols) = run_json(workspace_root, &["symbols", &rel])?;
    let intents = symbols["files"][0]["intents"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let Some(intent) = intents.iter().find(|i| i["name"] == r.intent.as_str()) else {
        return Err(WorkspaceError::NotFound(format!(
            "intent-ref:{reference}:{} declares no intent `{}`",
            rel, r.intent
        )));
    };
    if let Some(clause) = &r.clause {
        let id = format!("{}/{clause}", r.intent);
        let found = intent["clauses"]
            .as_array()
            .is_some_and(|cs| cs.iter().any(|c| c["id"] == id.as_str()));
        if !found && clause != "frame" {
            return Err(WorkspaceError::NotFound(format!(
                "intent-ref:{reference}:`{}` has no clause `{clause}`",
                r.intent
            )));
        }
    }
    Ok(r)
}

/// `intent-validate`: `intent check <dir>` per product (or once for a single
/// file / directory). `--strict` for products listed in `intent.strict_products`.
/// Prints one JSON object (`format=json`) or a summary line per target; the
/// exit code is 0 iff every target is `ok`.
pub fn validate(
    workspace_root: &Path,
    path: &str,
    format: &str,
    include_asis: bool,
) -> Result<i32, WorkspaceError> {
    let config = load_project_config(workspace_root).unwrap_or_default();
    let products_dir = crate::project_config::products_dir_path(workspace_root);
    let abs = if Path::new(path).is_absolute() {
        PathBuf::from(path)
    } else {
        workspace_root.join(path)
    };
    // `products` → every product; `products/<p>` → its intents; else as given.
    let targets: Vec<(Option<String>, PathBuf)> = if abs == products_dir || path.is_empty() {
        products_with_intents(workspace_root)
            .into_iter()
            .map(|p| (Some(p.clone()), product_intents_dir(workspace_root, &p)))
            .collect()
    } else if abs.parent() == Some(products_dir.as_path()) && abs.join("intents").is_dir() {
        let p = abs
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        vec![(Some(p), abs.join("intents"))]
    } else {
        let product = abs
            .strip_prefix(&products_dir)
            .ok()
            .and_then(|r| r.components().next())
            .map(|c| c.as_os_str().to_string_lossy().into_owned());
        vec![(product, abs)]
    };
    if targets.is_empty() {
        return Err(WorkspaceError::InvalidState(format!(
            "intent-validate:{path}:no products with an intents/ directory"
        )));
    }

    let mut all_ok = true;
    let mut reports = Vec::new();
    for (product, target) in targets {
        let strict = product
            .as_ref()
            .is_some_and(|p| config.intent.strict_products.contains(p));
        let rel = target
            .strip_prefix(workspace_root)
            .unwrap_or(&target)
            .to_string_lossy()
            .into_owned();
        let mut args = vec!["check", rel.as_str()];
        if strict {
            args.push("--strict");
        }
        if include_asis {
            args.push("--include-asis");
        }
        let (code, report) = run_json(workspace_root, &args)?;
        let ok = code == 0 && report["ok"] == Value::Bool(true);
        all_ok &= ok;
        let errors: Vec<Value> = report["files"]
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|f| f["diagnostics"].as_array().cloned().unwrap_or_default())
            .chain(
                report["program"]["diagnostics"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default(),
            )
            .filter(|d| d["level"] == "error")
            .collect();
        let failed: Vec<Value> = report["files"]
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|f| {
                let file = f["file"].clone();
                f["results"].as_array().cloned().unwrap_or_default().into_iter().filter_map(move |r| {
                    let s = r["status"].as_str().unwrap_or("");
                    (!matches!(s, "verified" | "skipped" | "asis-skipped"))
                        .then(|| serde_json::json!({"file": file, "name": r["name"], "status": s, "detail": r["detail"]}))
                })
            })
            .collect();
        if matches!(format, "text") {
            let s = &report["summary"];
            println!(
                "{} {}{} — {} verified, {} failed, {} error diagnostic(s), {} warning(s){}",
                if ok { "✅" } else { "❌" },
                rel,
                if strict { " (strict)" } else { "" },
                s["verified"],
                s["failed"].as_u64().unwrap_or(0)
                    + s["unknown"].as_u64().unwrap_or(0)
                    + s["error"].as_u64().unwrap_or(0)
                    + s["self_contradictory"].as_u64().unwrap_or(0),
                s["errors"],
                s["warnings"],
                if ok {
                    String::new()
                } else {
                    format!(" — run `intent check {rel}` for details")
                }
            );
            for d in errors.iter().take(10) {
                println!(
                    "   error[{}] {}:{} {}",
                    d["code"].as_str().unwrap_or(""),
                    d["file"].as_str().unwrap_or(""),
                    d["line"],
                    d["message"].as_str().unwrap_or("")
                );
            }
            for r in failed.iter().take(10) {
                println!(
                    "   {} {} {}",
                    r["status"].as_str().unwrap_or(""),
                    r["file"].as_str().unwrap_or(""),
                    r["name"].as_str().unwrap_or("")
                );
            }
        }
        reports.push(serde_json::json!({
            "product": product,
            "path": rel,
            "strict": strict,
            "ok": ok,
            "summary": report["summary"],
            "program": report["program"]["structure"],
            "errors": errors,
            "failed": failed,
        }));
    }
    if !matches!(format, "text") {
        let version = intent_binary()
            .and_then(|b| intent_version(&b))
            .map(|(v, _)| v);
        println!(
            "{}",
            serde_json::json!({
                "kind": "popsicle.intent_validate",
                "intent_version": version,
                "targets": reports,
                "ok": all_ok,
            })
        );
    }
    Ok(if all_ok { 0 } else { 1 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reference_format() {
        let r = IntentRef::parse("catalog/product#UpdateProduct/editor").unwrap();
        assert_eq!(r.product, "catalog");
        assert_eq!(r.domain, "product");
        assert_eq!(r.intent, "UpdateProduct");
        assert_eq!(r.clause.as_deref(), Some("editor"));
        let nested = IntentRef::parse("catalog/concepts/catalog#X").unwrap();
        assert_eq!(nested.domain, "concepts/catalog");
        assert!(IntentRef::parse("acceptance.intent#X").is_none());
        assert!(IntentRef::parse("catalog/product").is_none());
    }

    #[test]
    fn versions() {
        assert_eq!(parse_version("0.3.0"), Some((0, 3, 0)));
        assert_eq!(parse_version("0.3"), Some((0, 3, 0)));
        assert_eq!(parse_version("v1.12.4"), Some((1, 12, 4)));
        assert!(parse_version("0.x").is_none());
        // a patch requirement is honoured: 0.3.0 does not satisfy 0.3.1
        assert!(parse_version("0.3.0").unwrap() < parse_version("0.3.1").unwrap());
        assert!((0, 2, 9) < MIN_INTENT_VERSION);
    }

    #[test]
    fn project_can_require_a_patch_release() {
        let root = std::env::temp_dir().join(format!("popsicle-intent-ver-{}", std::process::id()));
        std::fs::create_dir_all(root.join(".popsicle")).unwrap();
        let write = |v: &str| {
            std::fs::write(
                root.join(".popsicle/project.yaml"),
                format!("version: 1\nintent:\n  version: \"{v}\"\n"),
            )
            .unwrap()
        };
        write("0.3.1");
        assert_eq!(required_version(&root), (0, 3, 1));
        write("0.2");
        assert_eq!(
            required_version(&root),
            MIN_INTENT_VERSION,
            "never below popsicle's own minimum"
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
