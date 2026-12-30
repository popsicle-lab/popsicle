//! Load `skill.yaml` and `.pipeline.yaml` from disk (ADR-002 skill load contract).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::skill_load::{SkillLoadResult, StateMachine};

/// Current `SkillLoadResult` / `state_machine` schema generation (ADR-002).
pub const SKILL_LOAD_SCHEMA_VERSION: &str = "1";

/// Errors loading skill or pipeline definitions from the filesystem.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadError {
    Io(String),
    Parse(String),
    MissingField(&'static str),
}

impl std::fmt::Display for LoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(m) => write!(f, "io: {m}"),
            Self::Parse(m) => write!(f, "parse: {m}"),
            Self::MissingField(fld) => write!(f, "missing field: {fld}"),
        }
    }
}

impl std::error::Error for LoadError {}

/// Minimal `skill.yaml` surface needed to produce [`SkillLoadResult`].
#[derive(Debug, Clone, Deserialize)]
struct SkillYaml {
    name: String,
    #[serde(default = "default_pkg_version")]
    version: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    artifacts: Vec<SkillArtifact>,
    #[serde(default)]
    method: Option<SkillMethod>,
    workflow: WorkflowYaml,
    /// Workflow state → what to do in it, in file order.
    #[serde(default)]
    prompts: serde_yaml::Mapping,
}

/// Where a skill's method comes from (`method.upstream`): a vendored
/// upstream `SKILL.md`, relative to the module root.
#[derive(Debug, Clone, Deserialize)]
struct SkillMethod {
    upstream: String,
}

/// An artifact a skill produces (`artifacts:` in `skill.yaml`).
#[derive(Debug, Clone, Deserialize, serde::Serialize, PartialEq, Eq)]
pub struct SkillArtifact {
    #[serde(rename = "type")]
    pub artifact_type: String,
    /// Template path relative to the skill directory.
    #[serde(default)]
    pub template: Option<String>,
    #[serde(default)]
    pub description: String,
    /// Where the artifact must be written in the repository, as glob
    /// patterns relative to its root (`{product}` is the issue's product,
    /// `*` stays within a directory, `**` spans directories). `stage
    /// complete` requires a matching file written by the run. Empty for an
    /// artifact that lives only in the stage document.
    #[serde(default)]
    pub lands_at: Vec<String>,
}

fn default_pkg_version() -> String {
    "0.1.0".into()
}

#[derive(Debug, Clone, Deserialize)]
struct WorkflowYaml {
    initial: String,
    #[serde(default)]
    states: HashMap<String, serde_yaml::Value>,
}

impl WorkflowYaml {
    /// Every `guard:` on any transition, in state-name order, deduplicated.
    fn guards(&self) -> Vec<String> {
        let mut names: Vec<&String> = self.states.keys().collect();
        names.sort();
        let mut out = Vec::new();
        for name in names {
            let Some(transitions) = self.states[name]
                .get("transitions")
                .and_then(|t| t.as_sequence())
            else {
                continue;
            };
            for t in transitions {
                if let Some(g) = t.get("guard").and_then(|g| g.as_str()) {
                    if !out.iter().any(|x: &String| x == g) {
                        out.push(g.to_string());
                    }
                }
            }
        }
        out
    }
}

/// Machine-enforced gate predicate on a pipeline stage.
///
/// Gates are the "machine" axis: evaluated by the engine at `stage complete`
/// *before* the human `requires_approval` axis, and **`approval_mode: auto`
/// cannot bypass them**. Authored in YAML as a list of single-key maps:
///
/// ```yaml
/// gate:
///   - check: unit          # a named check; the project binds it to a command
///   - assert: {file: ..., field: ..., op: ">=", value: 1}
/// ```
///
/// Pipelines ship with the module and are the same for every project, so they
/// only *name* checks; `.popsicle/project.yaml` → `checks:` binds each name to
/// the project's own command (a Dagger function, `make check`, ...). The engine
/// runs the command and records the evidence — the agent never reports a result.
#[derive(Debug, Clone)]
pub enum GateSpec {
    /// A named check, bound to a command in the project config.
    Check(String),
    /// A numeric/string field in a manifest satisfies `op value`.
    Assert(AssertGate),
    /// A summary field equals a count re-derived from an itemized list
    /// (catches hand-edited/fabricated gate numbers).
    ManifestRecomputes(ManifestRecomputesGate),
}

impl GateSpec {
    /// The check name, for `check:` gates.
    pub fn check_name(&self) -> Option<&str> {
        match self {
            GateSpec::Check(n) => Some(n),
            _ => None,
        }
    }
}

// serde_yaml 0.9 encodes externally-tagged enums as YAML `!tags`, but pipeline
// authors want plain single-key maps (`- check: unit`). Deserialize via a
// flattened raw struct and require exactly one variant key.
impl<'de> Deserialize<'de> for GateSpec {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Raw {
            #[serde(default)]
            check: Option<String>,
            #[serde(default)]
            assert: Option<AssertGate>,
            #[serde(default)]
            manifest_recomputes: Option<ManifestRecomputesGate>,
        }
        let raw = Raw::deserialize(deserializer)?;
        match (raw.check, raw.assert, raw.manifest_recomputes) {
            (Some(c), None, None) if !c.trim().is_empty() => Ok(GateSpec::Check(c)),
            (None, Some(a), None) => Ok(GateSpec::Assert(a)),
            (None, None, Some(m)) => Ok(GateSpec::ManifestRecomputes(m)),
            _ => Err(serde::de::Error::custom(
                "gate must have exactly one of: check | assert | manifest_recomputes",
            )),
        }
    }
}

/// `assert: {file, field, op, value}` — `file` may glob (newest match wins),
/// `field` is a dotted path into a YAML/JSON manifest.
#[derive(Debug, Clone, Deserialize)]
pub struct AssertGate {
    pub file: String,
    pub field: String,
    pub op: String,
    pub value: serde_yaml::Value,
}

/// `manifest_recomputes: {file, field, equals_count_of, where}` — `field` must
/// equal the number of items in list `equals_count_of` matching `where` (`k=v`).
#[derive(Debug, Clone, Deserialize)]
pub struct ManifestRecomputesGate {
    pub file: String,
    pub field: String,
    pub equals_count_of: String,
    #[serde(default, rename = "where")]
    pub where_clause: Option<String>,
}

/// A pipeline stage from `.pipeline.yaml`.
#[derive(Debug, Clone, Deserialize)]
pub struct PipelineStageDef {
    pub name: String,
    #[serde(default)]
    pub skill: Option<String>,
    #[serde(default)]
    pub skills: Vec<String>,
    pub description: String,
    #[serde(default)]
    pub depends_on: Vec<String>,
    #[serde(default)]
    pub requires_approval: bool,
    /// Machine-enforced gates. Empty = no gate.
    #[serde(default)]
    pub gate: Vec<GateSpec>,
    /// Lands conclusions in `products/` on the main line (ADR-036): completing
    /// it pins the product's commit, and a run whose checkout does not contain
    /// the pinned commit must rebase first.
    #[serde(default)]
    pub promotes: bool,
    /// A skill whose instructions the stage follows without producing its
    /// document.
    #[serde(default)]
    pub guide: Option<String>,
}

impl PipelineStageDef {
    /// Skills whose instructions the stage needs.
    pub fn instruction_skills(&self) -> Vec<&str> {
        let mut out = self.skill_names();
        out.extend(self.guide.as_deref().filter(|g| !out.contains(g)));
        out
    }

    /// Skill names for this stage (normalizes `skill` vs `skills`).
    pub fn skill_names(&self) -> Vec<&str> {
        if !self.skills.is_empty() {
            self.skills.iter().map(|s| s.as_str()).collect()
        } else if let Some(ref s) = self.skill {
            vec![s.as_str()]
        } else {
            vec![]
        }
    }
}

/// Pipeline definition loaded from `*.pipeline.yaml`.
#[derive(Debug, Clone, Deserialize)]
pub struct PipelineDef {
    pub name: String,
    pub description: String,
    pub stages: Vec<PipelineStageDef>,
    #[serde(default)]
    pub keywords: Vec<String>,
    #[serde(default)]
    pub scale: Option<String>,
    /// Which artifacts this pipeline may not change (anti-collusion):
    /// `delivery` runs may not touch requirements, `spec` runs may not touch
    /// acceptance bindings. Checked against the run's base commit at every
    /// stage completion.
    #[serde(default)]
    pub boundary: Option<Boundary>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Boundary {
    Delivery,
    Spec,
}

impl PipelineDef {
    /// Load from a `.pipeline.yaml` file path.
    pub fn load(path: &Path) -> Result<Self, LoadError> {
        let content = std::fs::read_to_string(path)
            .map_err(|e| LoadError::Io(format!("{}: {e}", path.display())))?;
        Self::parse(&content, &path.display().to_string())
    }

    /// Parse pipeline YAML; `origin` names the source in errors.
    pub fn parse(content: &str, origin: &str) -> Result<Self, LoadError> {
        serde_yaml::from_str(content).map_err(|e| LoadError::Parse(format!("{origin}: {e}")))
    }

    /// Every check name referenced by any stage gate, deduplicated.
    pub fn check_names(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .stages
            .iter()
            .flat_map(|s| {
                s.gate
                    .iter()
                    .filter_map(|g| g.check_name().map(str::to_string))
            })
            .collect();
        out.sort();
        out.dedup();
        out
    }

    /// Topological sanity: every `depends_on` names an existing stage.
    pub fn validate(&self) -> Result<(), LoadError> {
        let names: Vec<&str> = self.stages.iter().map(|s| s.name.as_str()).collect();
        for stage in &self.stages {
            for dep in &stage.depends_on {
                if !names.contains(&dep.as_str()) {
                    return Err(LoadError::Parse(format!(
                        "stage '{}' depends on unknown stage '{dep}'",
                        stage.name
                    )));
                }
            }
        }
        Ok(())
    }
}

/// Scan `dir` for subdirectories containing `skill.yaml`; load each into `out`.
pub fn load_skills_dir(dir: &Path, out: &mut Vec<LoadedSkill>) -> Result<usize, LoadError> {
    if !dir.is_dir() {
        return Ok(0);
    }
    let mut count = 0;
    for entry in std::fs::read_dir(dir).map_err(|e| LoadError::Io(e.to_string()))? {
        let entry = entry.map_err(|e| LoadError::Io(e.to_string()))?;
        let path = entry.path();
        if path.is_dir() {
            let skill_file = path.join("skill.yaml");
            if skill_file.is_file() {
                out.push(load_skill(&skill_file)?);
                count += 1;
            }
        }
    }
    Ok(count)
}

/// Scan `dir` for `*.pipeline.yaml` files.
pub fn load_pipelines_dir(dir: &Path) -> Result<Vec<PipelineDef>, LoadError> {
    let mut pipelines = Vec::new();
    if !dir.is_dir() {
        return Ok(pipelines);
    }
    for entry in std::fs::read_dir(dir).map_err(|e| LoadError::Io(e.to_string()))? {
        let entry = entry.map_err(|e| LoadError::Io(e.to_string()))?;
        let path = entry.path();
        if path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.ends_with(".pipeline.yaml"))
        {
            pipelines.push(PipelineDef::load(&path)?);
        }
    }
    pipelines.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(pipelines)
}

/// A skill loaded from disk: stable [`SkillLoadResult`] + source location.
#[derive(Debug, Clone)]
pub struct LoadedSkill {
    pub load_result: SkillLoadResult,
    pub source_dir: PathBuf,
    pub workflow_initial: String,
    pub description: String,
    /// Guards declared on the skill's workflow transitions. A finished
    /// document must satisfy all of them (`doc check`).
    pub guards: Vec<String>,
    pub artifacts: Vec<SkillArtifact>,
    /// Vendored upstream method (`vendor/.../SKILL.md`), module-relative.
    pub method_upstream: Option<String>,
    /// `(state, what to do in it)`, in the order the file has them.
    pub prompts: Vec<(String, String)>,
}

/// Load `skill.yaml` at `path` into ADR-002 [`SkillLoadResult`].
///
/// The returned `state_machine` is always the canonical 4-state machine
/// (pipeline-stage semantics live in [`PipelineSession`], not per-skill YAML).
pub fn load_skill(path: &Path) -> Result<LoadedSkill, LoadError> {
    let content = std::fs::read_to_string(path)
        .map_err(|e| LoadError::Io(format!("{}: {e}", path.display())))?;
    let yaml: SkillYaml = serde_yaml::from_str(&content)
        .map_err(|e| LoadError::Parse(format!("{}: {e}", path.display())))?;

    if yaml.name.trim().is_empty() {
        return Err(LoadError::MissingField("name"));
    }
    if yaml.workflow.initial.trim().is_empty() {
        return Err(LoadError::MissingField("workflow.initial"));
    }

    let source_dir = path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf();

    let load_result = SkillLoadResult {
        name: yaml.name,
        pkg_version: yaml.version,
        schema_version: SKILL_LOAD_SCHEMA_VERSION.to_string(),
        state_machine: StateMachine::canonical(),
    };

    Ok(LoadedSkill {
        guards: yaml.workflow.guards(),
        workflow_initial: yaml.workflow.initial,
        description: yaml.description,
        artifacts: yaml.artifacts,
        method_upstream: yaml.method.map(|m| m.upstream),
        prompts: yaml
            .prompts
            .into_iter()
            .filter_map(|(state, text)| {
                Some((state.as_str()?.to_string(), text.as_str()?.to_string()))
            })
            .collect(),
        load_result,
        source_dir,
    })
}
