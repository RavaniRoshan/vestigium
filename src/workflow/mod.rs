//! GitHub Actions workflow parsing with source locations.
//!
//! The parser is deliberately read-only: workflow YAML describes the job, but
//! Vestigium never executes steps from it. Only the operator's explicit
//! `capture` command is executed.

use crate::error::{AppError, AppResult};
use crate::evidence::{Role, CONFIG_REL_PATH, SCHEMA_CONFIG};
use crate::util::{
    atomic_write, basename, json_bytes_pretty, now_utc, sha256_hex, validate_relative_path,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::Path;
use yaml_rust2::parser::{Event, Parser};

// ---------------------------------------------------------------------------
// YAML tree with locations
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub enum NodeKind {
    Scalar(String),
    Sequence(Vec<Node>),
    Mapping(Vec<(Node, Node)>),
}

#[derive(Debug, Clone)]
pub struct Node {
    pub kind: NodeKind,
    pub start_line: usize,
    pub end_line: usize,
    pub start_col: usize,
}

impl Node {
    pub fn as_scalar(&self) -> Option<&str> {
        match &self.kind {
            NodeKind::Scalar(s) => Some(s.as_str()),
            _ => None,
        }
    }

    pub fn as_sequence(&self) -> Option<&[Node]> {
        match &self.kind {
            NodeKind::Sequence(v) => Some(v.as_slice()),
            _ => None,
        }
    }

    pub fn as_mapping(&self) -> Option<&[(Node, Node)]> {
        match &self.kind {
            NodeKind::Mapping(v) => Some(v.as_slice()),
            _ => None,
        }
    }

    pub fn get(&self, key: &str) -> Option<&Node> {
        self.as_mapping().and_then(|pairs| {
            pairs
                .iter()
                .find(|(k, _)| k.as_scalar() == Some(key))
                .map(|(_, v)| v)
        })
    }

    fn contains_key(&self, key: &str) -> bool {
        self.get(key).is_some()
    }
}

#[derive(Debug)]
struct ParsedYaml {
    root: Node,
}

fn parse_yaml_checked(source: &str) -> AppResult<ParsedYaml> {
    let mut parser = Parser::new_from_str(source);
    let mut duplicates: Vec<String> = Vec::new();
    let mut uses_anchors = false;

    loop {
        let (event, _mark) = parser
            .next_token()
            .map_err(|e| AppError::unsupported(format!("invalid workflow YAML: {e}")))?;
        match event {
            Event::StreamStart => continue,
            Event::DocumentStart => break,
            Event::StreamEnd => {
                return Err(AppError::unsupported("workflow YAML contains no document."))
            }
            other => {
                return Err(AppError::unsupported(format!(
                    "unexpected YAML event at document start: {other:?}"
                )))
            }
        }
    }

    let root = parse_node(&mut parser, &mut duplicates, &mut uses_anchors)?;

    // Consume the document end and make sure there is no second document.
    loop {
        let (event, _mark) = parser
            .next_token()
            .map_err(|e| AppError::unsupported(format!("invalid workflow YAML: {e}")))?;
        match event {
            Event::DocumentEnd => continue,
            Event::StreamEnd => break,
            Event::DocumentStart => {
                return Err(AppError::unsupported(
                    "multi-document workflow YAML is not supported in v1.",
                ))
            }
            _ => {}
        }
    }

    if uses_anchors {
        return Err(AppError::unsupported(
            "YAML anchors or aliases are not supported in v1; refusing an ambiguous workflow.",
        )
        .with_next("inline the anchored values and rerun vestigium init"));
    }
    if !duplicates.is_empty() {
        let keys = duplicates.join(", ");
        return Err(AppError::unsupported(format!(
            "duplicate YAML key(s) found: {keys}; refusing an ambiguous workflow."
        ))
        .with_next("remove the duplicate key(s) and rerun vestigium init"));
    }

    Ok(ParsedYaml { root })
}

fn parse_node(
    parser: &mut Parser<std::str::Chars<'_>>,
    duplicates: &mut Vec<String>,
    uses_anchors: &mut bool,
) -> AppResult<Node> {
    let (event, mark) = parser
        .next_token()
        .map_err(|e| AppError::unsupported(format!("invalid workflow YAML: {e}")))?;
    match event {
        Event::Scalar(value, _style, anchor, _tag) => {
            if anchor != 0 {
                *uses_anchors = true;
            }
            Ok(Node {
                kind: NodeKind::Scalar(value),
                start_line: mark.line(),
                end_line: mark.line(),
                start_col: mark.col(),
            })
        }
        Event::Alias(_) => {
            *uses_anchors = true;
            Ok(Node {
                kind: NodeKind::Scalar(String::new()),
                start_line: mark.line(),
                end_line: mark.line(),
                start_col: mark.col(),
            })
        }
        Event::SequenceStart(anchor, _tag) => {
            if anchor != 0 {
                *uses_anchors = true;
            }
            let mut items = Vec::new();
            let end_line;
            loop {
                let (peek, _) = parser
                    .peek()
                    .map_err(|e| AppError::unsupported(format!("invalid workflow YAML: {e}")))?;
                if matches!(peek, Event::SequenceEnd) {
                    let (_, end_mark) = parser.next_token().map_err(|e| {
                        AppError::unsupported(format!("invalid workflow YAML: {e}"))
                    })?;
                    end_line = end_mark.line();
                    break;
                }
                items.push(parse_node(parser, duplicates, uses_anchors)?);
            }
            Ok(Node {
                kind: NodeKind::Sequence(items),
                start_line: mark.line(),
                end_line,
                start_col: mark.col(),
            })
        }
        Event::MappingStart(anchor, _tag) => {
            if anchor != 0 {
                *uses_anchors = true;
            }
            let mut pairs = Vec::new();
            let mut seen: HashSet<String> = HashSet::new();
            let end_line;
            loop {
                let (peek, _) = parser
                    .peek()
                    .map_err(|e| AppError::unsupported(format!("invalid workflow YAML: {e}")))?;
                if matches!(peek, Event::MappingEnd) {
                    let (_, end_mark) = parser.next_token().map_err(|e| {
                        AppError::unsupported(format!("invalid workflow YAML: {e}"))
                    })?;
                    end_line = end_mark.line();
                    break;
                }
                let key = parse_node(parser, duplicates, uses_anchors)?;
                if let Some(k) = key.as_scalar() {
                    if k == "<<" {
                        *uses_anchors = true;
                    }
                    if !seen.insert(k.to_string()) {
                        duplicates.push(k.to_string());
                    }
                }
                let value = parse_node(parser, duplicates, uses_anchors)?;
                pairs.push((key, value));
            }
            Ok(Node {
                kind: NodeKind::Mapping(pairs),
                start_line: mark.line(),
                end_line,
                start_col: mark.col(),
            })
        }
        other => Err(AppError::unsupported(format!(
            "unexpected YAML event: {other:?}"
        ))),
    }
}

// ---------------------------------------------------------------------------
// Workflow inspection
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct StepSnapshot {
    pub index: usize,
    pub name: String,
    pub uses: Option<String>,
    pub run: Option<String>,
    #[serde(default)]
    pub with: BTreeMap<String, String>,
    #[serde(default)]
    pub has_if: bool,
    pub start_line: usize,
    pub end_line: usize,
}

#[derive(Debug, Clone)]
pub struct JobBase {
    pub job_id: String,
    pub job_name: Option<String>,
    pub runner_label: String,
    pub runner_line: usize,
    pub job_start_line: usize,
    pub job_end_line: usize,
    pub steps: Vec<StepSnapshot>,
}

#[derive(Debug, Clone)]
pub struct JobView {
    pub job_id: String,
    pub job_name: Option<String>,
    pub runner_label: String,
    pub runner_line: usize,
    pub job_start_line: usize,
    pub job_end_line: usize,
    pub steps: Vec<StepSnapshot>,
    pub selected: StepSnapshot,
}

pub fn is_linux_runner_label(label: &str) -> bool {
    let l = label.to_ascii_lowercase();
    l.starts_with("ubuntu-") || l.starts_with("debian-") || l.contains("linux")
}

pub fn parse_job(source: &str, job_id: &str) -> AppResult<JobBase> {
    let parsed = parse_yaml_checked(source)?;
    let root = &parsed.root;
    if root.as_mapping().is_none() {
        return Err(AppError::unsupported(
            "workflow root must be a YAML mapping.",
        ));
    }
    if let Some(on_node) = root.get("on") {
        if on_node.get("workflow_call").is_some() {
            return Err(AppError::unsupported(
                "this workflow is a reusable workflow ('on.workflow_call'); reusable workflows are unsupported in v1.",
            ));
        }
    }
    let jobs = root
        .get("jobs")
        .ok_or_else(|| AppError::unsupported("workflow has no 'jobs' mapping."))?;
    let job_pairs = jobs
        .as_mapping()
        .ok_or_else(|| AppError::unsupported("workflow 'jobs' must be a mapping."))?;

    let (job_key_node, job_node) = job_pairs
        .iter()
        .find(|(k, _)| k.as_scalar() == Some(job_id))
        .ok_or_else(|| {
            let available = job_pairs
                .iter()
                .filter_map(|(k, _)| k.as_scalar().map(|s| s.to_string()))
                .collect::<Vec<_>>()
                .join(", ");
            AppError::unsupported(format!(
                "job '{job_id}' was not found in the workflow (available jobs: {available})."
            ))
            .with_next("pass --job with one of the available job IDs")
        })?;

    if job_node.as_mapping().is_none() {
        return Err(AppError::unsupported(format!(
            "jobs.{job_id} must be a mapping."
        )));
    }

    if job_node.contains_key("uses") {
        return Err(AppError::unsupported(format!(
            "jobs.{job_id} is a reusable workflow call ('uses:'); reusable workflows are unsupported in v1."
        )));
    }
    if job_node.contains_key("strategy") || job_node.contains_key("matrix") {
        return Err(AppError::unsupported(format!(
            "jobs.{job_id} uses a matrix/strategy; matrices are unsupported in v1."
        )));
    }
    if job_node.contains_key("container") {
        return Err(AppError::unsupported(format!(
            "jobs.{job_id} uses a container; container jobs are unsupported in v1."
        )));
    }
    if job_node.contains_key("services") {
        return Err(AppError::unsupported(format!(
            "jobs.{job_id} defines services; service containers are unsupported in v1."
        )));
    }

    let runs_on = job_node.get("runs-on").ok_or_else(|| {
        AppError::unsupported(format!("jobs.{job_id} has no 'runs-on' runner label."))
    })?;
    let runner_label = match &runs_on.kind {
        NodeKind::Scalar(value) => value.trim().to_string(),
        NodeKind::Sequence(_) => {
            return Err(AppError::unsupported(format!(
                "jobs.{job_id}.runs-on is a list; v1 requires one literal Linux runner label."
            )))
        }
        NodeKind::Mapping(_) => {
            return Err(AppError::unsupported(format!(
                "jobs.{job_id}.runs-on is a mapping; v1 requires one literal Linux runner label."
            )))
        }
    };
    if runner_label.is_empty() {
        return Err(AppError::unsupported(format!(
            "jobs.{job_id}.runs-on is empty."
        )));
    }
    if runner_label.contains("${{") || runner_label.contains("}}") {
        return Err(AppError::unsupported(format!(
            "jobs.{job_id}.runs-on is expression-built ('{runner_label}'); expressions are unsupported in v1."
        )));
    }
    if !is_linux_runner_label(&runner_label) {
        return Err(AppError::unsupported(format!(
            "jobs.{job_id}.runs-on '{runner_label}' is not a literal Linux label; v1 supports Linux runners only."
        )));
    }

    let steps_node = job_node
        .get("steps")
        .ok_or_else(|| AppError::unsupported(format!("jobs.{job_id} has no 'steps' sequence.")))?;
    let steps_seq = steps_node
        .as_sequence()
        .ok_or_else(|| AppError::unsupported(format!("jobs.{job_id}.steps must be a sequence.")))?;
    if steps_seq.is_empty() {
        return Err(AppError::unsupported(format!(
            "jobs.{job_id}.steps is empty."
        )));
    }

    let mut steps = Vec::new();
    for (i, step_node) in steps_seq.iter().enumerate() {
        let index = i + 1;
        let pairs = step_node.as_mapping().ok_or_else(|| {
            AppError::unsupported(format!("jobs.{job_id}.steps[{index}] is not a mapping."))
        })?;
        let mut name: Option<String> = None;
        let mut uses: Option<String> = None;
        let mut run: Option<String> = None;
        let mut with: BTreeMap<String, String> = BTreeMap::new();

        for (k, v) in pairs {
            let Some(key) = k.as_scalar() else {
                continue;
            };
            match key {
                "name" => {
                    name = Some(v.as_scalar().unwrap_or("").trim().to_string());
                }
                "uses" => {
                    let value = v.as_scalar().ok_or_else(|| {
                        AppError::unsupported(format!(
                            "jobs.{job_id}.steps[{index}].uses must be a scalar."
                        ))
                    })?;
                    uses = Some(value.trim().to_string());
                }
                "run" => {
                    let value = v.as_scalar().ok_or_else(|| {
                        AppError::unsupported(format!(
                            "jobs.{job_id}.steps[{index}].run must be a scalar."
                        ))
                    })?;
                    run = Some(value.to_string());
                }
                "with" => {
                    if let Some(with_pairs) = v.as_mapping() {
                        for (wk, wv) in with_pairs {
                            let (Some(wkey), Some(wval)) = (wk.as_scalar(), wv.as_scalar()) else {
                                continue;
                            };
                            // Keep only simple literal values; never copy
                            // expressions or secret references into config.
                            if wval.contains("${{")
                                || wval.to_ascii_lowercase().contains("secrets.")
                                || wval.contains('\n')
                                || wval.len() > 200
                            {
                                continue;
                            }
                            with.insert(wkey.to_string(), wval.to_string());
                        }
                    }
                }
                _ => {}
            }
        }

        if uses.is_some() && run.is_some() {
            return Err(AppError::unsupported(format!(
                "jobs.{job_id}.steps[{index}] has both 'uses' and 'run'; this is ambiguous."
            )));
        }
        if uses.is_none() && run.is_none() {
            return Err(AppError::unsupported(format!(
                "jobs.{job_id}.steps[{index}] has neither 'uses' nor 'run'."
            )));
        }

        let resolved_name = name
            .filter(|n| !n.is_empty())
            .or_else(|| uses.clone())
            .unwrap_or_else(|| format!("Step {index}"));

        let has_if = pairs.iter().any(|(k, _)| k.as_scalar() == Some("if"));
        steps.push(StepSnapshot {
            index,
            name: resolved_name,
            uses,
            run,
            with,
            has_if,
            start_line: step_node.start_line,
            end_line: step_node.end_line,
        });
    }

    let job_name = job_node
        .get("name")
        .and_then(|n| n.as_scalar())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    Ok(JobBase {
        job_id: job_id.to_string(),
        job_name,
        runner_label,
        runner_line: runs_on.start_line,
        job_start_line: job_key_node.start_line,
        job_end_line: job_node.end_line,
        steps,
    })
}

pub fn select_step(base: &JobBase, step_index: usize) -> AppResult<JobView> {
    if step_index == 0 {
        return Err(AppError::usage(
            "step numbering is one-based; pass --step 1 or greater.",
        ));
    }
    let job_id = &base.job_id;
    let selected = base.steps.get(step_index - 1).cloned().ok_or_else(|| {
        let available = base
            .steps
            .iter()
            .map(|s| format!("{}: {}", s.index, s.name))
            .collect::<Vec<_>>()
            .join(", ");
        AppError::unsupported(format!(
            "step {step_index} does not exist in jobs.{job_id}; the job has {} step(s): {available}.",
            base.steps.len()
        ))
        .with_next("run vestigium init again with an existing one-based --step value")
    })?;

    if selected.run.is_none() {
        return Err(AppError::unsupported(format!(
            "jobs.{job_id}.steps[{step_index}] is not a shell 'run' step; select the build step."
        ))
        .with_next("use the one-based index of the shell build step"));
    }
    if looks_like_deploy_or_publish(&selected.name, selected.run.as_deref().unwrap_or("")) {
        return Err(AppError::unsupported(format!(
            "jobs.{job_id}.steps[{step_index}] looks like a deploy or publish step; Vestigium does not execute or patch deployment/publishing steps."
        ))
        .with_next("select the build step instead"));
    }

    Ok(JobView {
        job_id: base.job_id.clone(),
        job_name: base.job_name.clone(),
        runner_label: base.runner_label.clone(),
        runner_line: base.runner_line,
        job_start_line: base.job_start_line,
        job_end_line: base.job_end_line,
        steps: base.steps.clone(),
        selected,
    })
}

pub fn inspect_workflow(source: &str, job_id: &str, step_index: usize) -> AppResult<JobView> {
    let base = parse_job(source, job_id)?;
    select_step(&base, step_index)
}

pub fn looks_like_deploy_or_publish(name: &str, run: &str) -> bool {
    let haystack = format!("{} {}", name, run).to_ascii_lowercase();
    [
        "deploy",
        "publish",
        "gh-pages",
        "upload-pages-artifact",
        "deploy-pages",
    ]
    .iter()
    .any(|needle| haystack.contains(needle))
}

/// Actions that are safe and useful in the manual build-only verification
/// workflow. Pages publishing/configuration actions are intentionally excluded.
pub fn is_build_only_action(uses: &str) -> bool {
    let u = uses.to_ascii_lowercase();
    if u.starts_with("./") || u.starts_with("../") {
        return false;
    }
    let disallowed = [
        "deploy",
        "publish",
        "gh-pages",
        "upload-pages-artifact",
        "configure-pages",
        "login-action",
        "release",
    ];
    !disallowed.iter().any(|needle| u.contains(needle))
}

// ---------------------------------------------------------------------------
// Config file
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ActionSnapshot {
    pub name: Option<String>,
    pub uses: String,
    #[serde(default)]
    pub with: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Config {
    pub schema_version: String,
    pub workflow_path: String,
    pub workflow_sha256: String,
    pub job_id: String,
    pub job_name: Option<String>,
    pub runner_label: String,
    /// One-based index of the selected build step at init time.
    pub step_index: usize,
    pub step_name: String,
    pub step_run: String,
    pub output_dirs: Vec<String>,
    #[serde(default)]
    pub output_excludes: Vec<String>,
    #[serde(default)]
    pub job_line_start: usize,
    #[serde(default)]
    pub job_line_end: usize,
    #[serde(default)]
    pub runner_line: usize,
    #[serde(default)]
    pub build_step_line: usize,
    #[serde(default)]
    pub setup_actions: Vec<ActionSnapshot>,
    pub created_at: String,
}

/// Resolve init arguments without writing anything yet. The caller prints the
/// resolved name/command before calling `save_config`.
pub fn build_config(
    workflow_path: &str,
    job_id: &str,
    step_index: usize,
    output_dirs: &[String],
    output_excludes: &[String],
) -> AppResult<Config> {
    validate_relative_path(workflow_path)?;
    if output_dirs.is_empty() {
        return Err(AppError::usage(
            "at least one --output-dir is required to check declared outputs.",
        ));
    }
    for dir in output_dirs {
        validate_relative_path(dir)?;
    }
    for exclude in output_excludes {
        validate_relative_path(exclude)?;
    }

    let bytes = fs::read(workflow_path).map_err(|e| {
        AppError::unsupported(format!("cannot read workflow at '{workflow_path}': {e}"))
            .with_next("check --workflow and run vestigium init again")
    })?;
    let source = String::from_utf8(bytes.clone()).map_err(|_| {
        AppError::unsupported(format!("workflow '{workflow_path}' is not valid UTF-8."))
    })?;
    let view = inspect_workflow(&source, job_id, step_index)?;
    let setup_actions = view
        .steps
        .iter()
        .filter_map(|s| {
            s.uses.as_ref().map(|uses| ActionSnapshot {
                name: Some(s.name.clone()),
                uses: uses.clone(),
                with: s.with.clone(),
            })
        })
        .collect();

    Ok(Config {
        schema_version: SCHEMA_CONFIG.to_string(),
        workflow_path: workflow_path.to_string(),
        workflow_sha256: sha256_hex(&bytes),
        job_id: job_id.to_string(),
        job_name: view.job_name,
        runner_label: view.runner_label,
        step_index,
        step_name: view.selected.name,
        step_run: view.selected.run.unwrap_or_default(),
        output_dirs: output_dirs.to_vec(),
        output_excludes: output_excludes.to_vec(),
        job_line_start: view.job_start_line,
        job_line_end: view.job_end_line,
        runner_line: view.runner_line,
        build_step_line: view.selected.start_line,
        setup_actions,
        created_at: now_utc(),
    })
}

pub fn save_config(config: &Config, path: &Path) -> AppResult<()> {
    let bytes = json_bytes_pretty(config)?;
    atomic_write(path, &bytes)
}

pub fn load_config(path: &Path) -> AppResult<Config> {
    let bytes = fs::read(path).map_err(|e| {
        AppError::usage(format!(
            "cannot read Vestigium config at '{}': {e}",
            path.display()
        ))
        .with_next("run vestigium init --workflow <path> --job <id> --step <n>")
    })?;
    let config: Config = serde_json::from_slice(&bytes).map_err(|e| {
        AppError::unsupported(format!(
            "cannot parse Vestigium config at '{}': {e}",
            path.display()
        ))
        .with_next("rerun vestigium init")
    })?;
    if config.schema_version != SCHEMA_CONFIG {
        return Err(AppError::unsupported(format!(
            "config at '{}' uses schema '{}'; expected '{SCHEMA_CONFIG}'.",
            path.display(),
            config.schema_version
        )));
    }
    Ok(config)
}

pub fn default_config_path() -> &'static Path {
    Path::new(CONFIG_REL_PATH)
}

pub fn summarize_step(view: &JobView) -> String {
    format!(
        "step {} (1-based): {} — {}",
        view.selected.index,
        view.selected.name,
        view.selected.run.as_deref().unwrap_or("")
    )
}

/// Find the line (one-based) of a selected step's sequence item. Returns an
/// error when the anchor is not unambiguous.
pub fn step_anchor_line(source: &str, view: &JobView) -> AppResult<usize> {
    let lines: Vec<&str> = source.split_inclusive('\n').collect();
    let idx = view
        .selected
        .start_line
        .checked_sub(1)
        .ok_or_else(|| AppError::unsupported("invalid step anchor line."))?;
    let line = lines.get(idx).copied().unwrap_or("");
    let trimmed = line.trim_start();
    if !trimmed.starts_with('-') {
        return Err(AppError::unsupported(format!(
            "ambiguous insertion anchor: selected step line {} does not start with '-'.",
            view.selected.start_line
        ))
        .with_next("use a workflow whose steps are formatted as '- name:' sequence items"));
    }
    Ok(view.selected.start_line)
}

pub fn workflow_file_name(path: &str) -> String {
    basename(Path::new(path))
}

/// Build a manual, build-only verification workflow in the report directory.
/// This is intentionally separate from `.github/workflows`.
pub fn render_manual_workflow(
    view: &JobView,
    target_runner_label: &str,
    packages: &[String],
    fix_mode: &str,
) -> String {
    let mut out = String::new();
    out.push_str("# Vestigium manual build verification workflow (NOT active).\n");
    out.push_str("# This file lives in the report directory. Copy it into .github/workflows/\n");
    out.push_str("# only after review. A real GitHub Actions run needs separate approval.\n");
    out.push_str("# Read-only repository access; no Pages publishing; no inherited credentials.\n");
    out.push_str("name: Vestigium manual build verification\n");
    out.push_str("on:\n  workflow_dispatch:\n\n");
    out.push_str("permissions:\n  contents: read\n\n");
    out.push_str("jobs:\n  verify-build:\n");
    out.push_str(&format!(
        "    runs-on: {}\n",
        yaml_double_quoted(target_runner_label)
    ));
    out.push_str("    timeout-minutes: 20\n");
    out.push_str("    steps:\n");

    let checkout = view.steps.iter().find(|s| {
        !s.has_if
            && s.uses
                .as_deref()
                .map(|u| u.starts_with("actions/checkout@"))
                .unwrap_or(false)
    });
    if let Some(step) = checkout {
        out.push_str(&format!(
            "      - name: {}\n",
            yaml_double_quoted(&format!("{} (read-only)", step.name))
        ));
        out.push_str(&format!(
            "        uses: {}\n",
            step.uses.as_deref().unwrap_or("actions/checkout@v4")
        ));
        out.push_str("        with:\n          persist-credentials: false\n");
    } else {
        out.push_str("      - name: Checkout (read-only)\n");
        out.push_str("        uses: actions/checkout@v4\n");
        out.push_str("        with:\n          persist-credentials: false\n");
    }

    for step in &view.steps {
        if step.index == view.selected.index || step.has_if {
            continue;
        }
        let Some(uses) = step.uses.as_deref() else {
            continue;
        };
        if !is_build_only_action(uses) {
            continue;
        }
        if uses.starts_with("actions/checkout@") {
            continue;
        }
        out.push_str(&format!(
            "      - name: {}\n",
            yaml_double_quoted(&step.name)
        ));
        out.push_str(&format!("        uses: {}\n", yaml_double_quoted(uses)));
        let mut with_lines: Vec<(String, String)> = Vec::new();
        for (k, v) in &step.with {
            // Only copy simple, non-expression version-like options.
            let key_ok = [
                "node-version",
                "python-version",
                "go-version",
                "java-version",
                "ruby-version",
                "dotnet-version",
                "version",
            ]
            .contains(&k.as_str());
            if key_ok && v.len() <= 60 && !v.contains("${{") && !v.contains('\n') {
                with_lines.push((k.clone(), v.clone()));
            }
        }
        if !with_lines.is_empty() {
            out.push_str("        with:\n");
            for (k, v) in with_lines {
                out.push_str(&format!("          {}: {}\n", k, yaml_double_quoted(&v)));
            }
        }
    }

    if fix_mode == "workflow-setup-step" && !packages.is_empty() {
        out.push_str(&format!(
            "      - name: {}\n",
            yaml_double_quoted(&format!("Ensure {} is available", packages.join(" and ")))
        ));
        out.push_str("        run: |\n");
        out.push_str("          sudo apt-get update\n");
        out.push_str(&format!(
            "          sudo apt-get install -y --no-install-recommends {}\n",
            packages.join(" ")
        ));
    }

    out.push_str(&format!(
        "      - name: {}\n",
        yaml_double_quoted(&format!("{} (build only)", view.selected.name))
    ));
    out.push_str(&format!(
        "        run: {}\n",
        yaml_double_quoted(view.selected.run.as_deref().unwrap_or(""))
    ));
    out
}

pub fn yaml_double_quoted(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_string())
}

/// Resolve a workflow path and selected step from an already-loaded config.
pub fn config_step_matches_view(config: &Config, view: &JobView) -> bool {
    view.runner_label == config.runner_label
        && view.selected.name == config.step_name
        && view.selected.run.as_deref() == Some(config.step_run.as_str())
}

pub fn default_output_dirs() -> Vec<String> {
    vec!["site/dist".to_string()]
}

pub fn role_display(role: Role) -> &'static str {
    match role {
        Role::Source => "source",
        Role::Target => "target",
        Role::Repaired => "repaired",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = include_str!("../../examples/static-site/.github/workflows/pages.yml");

    #[test]
    fn sample_resolves_fourth_step_with_locations() {
        let view = inspect_workflow(SAMPLE, "deploy", 4).unwrap();
        assert_eq!(view.runner_label, "ubuntu-22.04");
        assert_eq!(view.runner_line, 14);
        assert_eq!(view.steps.len(), 4);
        assert_eq!(view.selected.index, 4);
        assert_eq!(view.selected.name, "Build site");
        assert_eq!(view.selected.run.as_deref(), Some("bash site/build.sh"));
        assert_eq!(view.selected.start_line, 24);
    }

    #[test]
    fn step_zero_is_a_usage_error() {
        let err = inspect_workflow(SAMPLE, "deploy", 0).unwrap_err();
        assert_eq!(err.code, 2);
    }

    #[test]
    fn expression_runner_is_unsupported() {
        let yaml = "jobs:\n  deploy:\n    runs-on: ${{ matrix.os }}\n    steps:\n      - name: Build\n        run: make\n";
        let err = inspect_workflow(yaml, "deploy", 1).unwrap_err();
        assert_eq!(err.code, 3);
        assert!(err.message.contains("expression"));
    }

    #[test]
    fn matrix_job_is_unsupported() {
        let yaml = "jobs:\n  deploy:\n    strategy:\n      matrix:\n        os: [ubuntu-22.04]\n    runs-on: ubuntu-22.04\n    steps:\n      - name: Build\n        run: make\n";
        let err = inspect_workflow(yaml, "deploy", 1).unwrap_err();
        assert_eq!(err.code, 3);
        assert!(err.message.contains("matrix"));
    }

    #[test]
    fn duplicate_keys_and_anchors_are_refused() {
        let dup = "jobs:\n  deploy:\n    runs-on: ubuntu-22.04\n    runs-on: ubuntu-24.04\n    steps:\n      - name: Build\n        run: make\n";
        assert!(inspect_workflow(dup, "deploy", 1)
            .unwrap_err()
            .message
            .contains("duplicate"));
        let anchored = "x: &label ubuntu-22.04\njobs:\n  deploy:\n    runs-on: *label\n    steps:\n      - name: Build\n        run: make\n";
        assert!(inspect_workflow(anchored, "deploy", 1)
            .unwrap_err()
            .message
            .contains("anchor"));
    }

    #[test]
    fn deployment_step_cannot_be_selected() {
        let yaml = "jobs:\n  deploy:\n    runs-on: ubuntu-22.04\n    steps:\n      - name: Deploy site\n        run: ./deploy.sh\n";
        let err = inspect_workflow(yaml, "deploy", 1).unwrap_err();
        assert_eq!(err.code, 3);
        assert!(err.message.contains("deploy"));
    }

    #[test]
    fn top_level_workflow_call_is_unsupported() {
        let yaml = "on:\n  workflow_call:\njobs:\n  deploy:\n    runs-on: ubuntu-22.04\n    steps:\n      - name: Build\n        run: make\n";
        let err = inspect_workflow(yaml, "deploy", 1).unwrap_err();
        assert_eq!(err.code, 3);
        assert!(err.message.contains("reusable workflow"));
    }

    #[test]
    fn reusable_container_and_service_jobs_are_unsupported() {
        let reusable = "jobs:\n  deploy:\n    uses: org/repo/.github/workflows/build.yml@main\n";
        let err = inspect_workflow(reusable, "deploy", 1).unwrap_err();
        assert_eq!(err.code, 3);
        assert!(err.message.contains("reusable"));

        let container = "jobs:\n  deploy:\n    runs-on: ubuntu-22.04\n    container: ubuntu:24.04\n    steps:\n      - name: Build\n        run: make\n";
        let err = inspect_workflow(container, "deploy", 1).unwrap_err();
        assert_eq!(err.code, 3);
        assert!(err.message.contains("container"));

        let services = "jobs:\n  deploy:\n    runs-on: ubuntu-22.04\n    services:\n      db:\n        image: redis\n    steps:\n      - name: Build\n        run: make\n";
        let err = inspect_workflow(services, "deploy", 1).unwrap_err();
        assert_eq!(err.code, 3);
        assert!(err.message.contains("services"));
    }

    #[test]
    fn unsupported_linux_label_forms_are_refused() {
        let list = "jobs:\n  deploy:\n    runs-on: [self-hosted, linux]\n    steps:\n      - name: Build\n        run: make\n";
        assert_eq!(inspect_workflow(list, "deploy", 1).unwrap_err().code, 3);
        let mac = "jobs:\n  deploy:\n    runs-on: macos-15\n    steps:\n      - name: Build\n        run: make\n";
        assert_eq!(inspect_workflow(mac, "deploy", 1).unwrap_err().code, 3);
    }

    #[test]
    fn manual_workflow_is_build_only() {
        let view = inspect_workflow(SAMPLE, "deploy", 4).unwrap();
        let manual = render_manual_workflow(
            &view,
            "ubuntu-26.04",
            &["rsync".into()],
            "workflow-setup-step",
        );
        assert!(manual.contains("contents: read"));
        assert!(manual.contains("workflow_dispatch"));
        assert!(manual.contains("persist-credentials: false"));
        assert!(manual.contains("apt-get install -y --no-install-recommends rsync"));
        assert!(!manual.contains("configure-pages"));
        assert!(!manual.contains("pages: write"));
        assert!(!manual.contains("id-token: write"));
        assert!(!manual.contains("secrets."));
    }
}
