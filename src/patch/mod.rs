//! Minimal, reviewable workflow patch generation.
//!
//! A proposal only changes the selected job's literal `runs-on` label and
//! inserts one fixed setup step before the selected build step. The YAML is
//! never reserialized and the user's working tree is never modified.

use crate::error::{AppError, AppResult};
use crate::evidence::{CandidateFix, FileRef, Finding, Manifest, PatchRef, RunRecord};
use crate::inventory::{spec_for_package, spec_for_tool, TOOL_SPECS};
use crate::report::{render_report, write_patch_file, write_report_dir};
use crate::util::{
    basename, json_bytes_pretty, now_utc, read_json, sha256_hex, validate_relative_path,
};
use crate::workflow::{parse_job, render_manual_workflow, JobBase, JobView, StepSnapshot};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const FIX_MODE_WORKFLOW: &str = "workflow-setup-step";
pub const FIX_MODE_IMAGE: &str = "image-prerequisite";
pub const SUPPORTED_TARGET_LABELS: &[&str] = &[
    "ubuntu-20.04",
    "ubuntu-22.04",
    "ubuntu-24.04",
    "ubuntu-26.04",
];
pub const MANUAL_WORKFLOW_NAME: &str = "manual-verify.yml";
pub const IMAGE_RECIPE_NAME: &str = "image-recipe.sh";

#[derive(Debug, Clone)]
pub struct ProposeOptions {
    pub migration_dir: PathBuf,
    pub target: String,
    pub out: PathBuf,
    pub fix_mode: String,
}

#[derive(Debug)]
pub struct ProposeOutcome {
    pub patch_path: PathBuf,
    pub sha256: String,
    pub empty: bool,
    pub mode: String,
    pub manual_workflow: Option<PathBuf>,
    pub image_recipe: Option<PathBuf>,
}

#[derive(Debug, Clone)]
struct PreparedFix {
    target_label: String,
    tools: Vec<String>,
    packages: Vec<String>,
    package_source_notes: Vec<String>,
}

fn support_target_label(target: &str) -> AppResult<()> {
    if SUPPORTED_TARGET_LABELS.contains(&target) {
        Ok(())
    } else {
        Err(AppError::unsupported(format!(
            "target runner label '{target}' is unsupported for automatic recommendations; supported Ubuntu targets: {}.",
            SUPPORTED_TARGET_LABELS.join(", ")
        ))
        .with_next("pass --target one of the supported Ubuntu labels"))
    }
}

fn package_source_notes(packages: &[String]) -> Vec<String> {
    packages
        .iter()
        .filter_map(|p| spec_for_package(p))
        .map(|spec| {
            if spec.component == "universe" {
                format!(
                    "Package '{}' is in Ubuntu component 'universe': enable the universe apt source if the target image has it disabled (a configured package source is required).",
                    spec.package
                )
            } else {
                format!(
                    "Package '{}' is in Ubuntu component '{}': standard Ubuntu apt sources are sufficient when that component is enabled.",
                    spec.package, spec.component
                )
            }
        })
        .collect()
}

fn prepare_fix(findings: &[Finding], source: &RunRecord) -> AppResult<PreparedFix> {
    if findings.is_empty() {
        return Err(AppError::unsupported(
            "the comparison has no findings, so there is no migration change to propose.",
        ));
    }
    if let Some(blocking) = findings.iter().find(|f| !f.patchable) {
        return Err(AppError::unsupported(format!(
            "finding {} ({}) requires operator action and cannot be auto-patched; refusing to generate an unsafe workflow change.",
            blocking.rule_id,
            blocking.state.as_str()
        ))
        .with_next("resolve the finding in the report, then rerun compare"));
    }
    if source.workflow.is_none() {
        return Err(AppError::unsupported(
            "source record has no workflow identity; run vestigium init and recapture.",
        ));
    }
    if source.selected_step.is_none() {
        return Err(AppError::unsupported(
            "source record has no selected step; run vestigium init and recapture.",
        ));
    }

    let mut tools: Vec<String> = Vec::new();
    let mut packages: Vec<String> = Vec::new();
    for spec in TOOL_SPECS {
        let referenced = findings.iter().any(|f| {
            f.patchable
                && f.candidate_dependency
                    .as_ref()
                    .map(|d| d.tool == spec.tool)
                    .unwrap_or(false)
        });
        if referenced {
            tools.push(spec.tool.to_string());
            packages.push(spec.package.to_string());
        }
    }
    if packages.is_empty() {
        return Err(AppError::unsupported(
            "no allowlisted package was identified by a patchable finding.",
        ));
    }
    Ok(PreparedFix {
        target_label: String::new(),
        tools,
        packages,
        package_source_notes: Vec::new(),
    })
}

fn split_line_ending(line: &str) -> (&str, &str) {
    if let Some(s) = line.strip_suffix("\r\n") {
        (s, "\r\n")
    } else if let Some(s) = line.strip_suffix('\n') {
        (s, "\n")
    } else {
        (line, "")
    }
}

fn replace_runner_label_line(
    source: &str,
    line_no: usize,
    old_label: &str,
    new_label: &str,
) -> AppResult<(String, String)> {
    let mut lines: Vec<String> = source
        .split_inclusive('\n')
        .map(|s| s.to_string())
        .collect();
    if line_no == 0 || line_no > lines.len() {
        return Err(AppError::unsupported(format!(
            "ambiguous runs-on anchor: line {line_no} is outside the workflow."
        )));
    }
    let (content, ending) = split_line_ending(&lines[line_no - 1]);
    let replaced = replace_scalar_on_line(content, old_label, new_label)?;
    let new_line = format!("{replaced}{ending}");
    lines[line_no - 1] = new_line.clone();
    Ok((lines.concat(), new_line))
}

fn replace_scalar_on_line(content: &str, old_label: &str, new_label: &str) -> AppResult<String> {
    let trimmed = content.trim_start();
    let indent_len = content.len() - trimmed.len();
    let indent = &content[..indent_len];
    let Some(after_key) = trimmed.strip_prefix("runs-on") else {
        return Err(AppError::unsupported(format!(
            "ambiguous runs-on anchor: line is not a 'runs-on' entry: {content}"
        )));
    };
    let after_key_trimmed = after_key.trim_start();
    let spaces_between = &after_key[..after_key.len() - after_key_trimmed.len()];
    let Some(after_colon) = after_key_trimmed.strip_prefix(':') else {
        return Err(AppError::unsupported(format!(
            "ambiguous runs-on anchor: expected 'runs-on: <label>': {content}"
        )));
    };

    // Find a trailing comment outside quotes.
    let mut quote: Option<char> = None;
    let mut comment_at: Option<usize> = None;
    for (i, ch) in after_colon.char_indices() {
        match quote {
            Some(q) => {
                if ch == q {
                    quote = None;
                }
            }
            None => {
                if ch == '\'' || ch == '"' {
                    quote = Some(ch);
                } else if ch == '#'
                    && (i == 0
                        || after_colon[..i]
                            .chars()
                            .last()
                            .map(|c| c.is_whitespace())
                            .unwrap_or(false))
                {
                    comment_at = Some(i);
                    break;
                }
            }
        }
    }
    let (value_part, comment) = match comment_at {
        Some(i) => (&after_colon[..i], &after_colon[i..]),
        None => (after_colon, ""),
    };
    let value_trimmed_start = value_part.trim_start();
    let leading_ws = &value_part[..value_part.len() - value_trimmed_start.len()];
    let value_trimmed_end = value_trimmed_start.trim_end();
    let trailing_ws = &value_trimmed_start[value_trimmed_end.len()..];
    if value_trimmed_end.is_empty() {
        return Err(AppError::unsupported(
            "ambiguous runs-on anchor: the runner label value is empty.",
        ));
    }

    let new_token = if let Some(inner) = strip_matching_quotes(value_trimmed_end) {
        let (q, inner_val) = inner;
        if inner_val != old_label {
            return Err(AppError::unsupported(format!(
                "runs-on anchor changed: expected label '{old_label}', found '{inner_val}'."
            )));
        }
        format!("{q}{new_label}{q}")
    } else {
        if value_trimmed_end != old_label {
            return Err(AppError::unsupported(format!(
                "runs-on anchor changed: expected label '{old_label}', found '{value_trimmed_end}'."
            )));
        }
        new_label.to_string()
    };

    Ok(format!(
        "{indent}runs-on{spaces_between}:{leading_ws}{new_token}{trailing_ws}{comment}"
    ))
}

fn strip_matching_quotes(value: &str) -> Option<(char, &str)> {
    let mut chars = value.chars();
    let first = chars.next()?;
    if (first == '\'' || first == '"') && value.chars().count() >= 2 && value.ends_with(first) {
        let inner = &value[first.len_utf8()..value.len() - first.len_utf8()];
        Some((first, inner))
    } else {
        None
    }
}

fn setup_block_lines(indent: &str, packages: &[String]) -> Vec<String> {
    let title = if packages.len() == 1 {
        format!("Ensure {} is available", packages[0])
    } else {
        "Ensure build prerequisites are available".to_string()
    };
    vec![
        format!("{indent}- name: {title}"),
        format!("{indent}  run: |"),
        format!("{indent}    sudo apt-get update"),
        format!(
            "{indent}    sudo apt-get install -y --no-install-recommends {}",
            packages.join(" ")
        ),
    ]
}

fn insert_before_line(source: &str, line_no: usize, block_lines: &[String]) -> AppResult<String> {
    let lines: Vec<&str> = source.split_inclusive('\n').collect();
    if line_no == 0 || line_no > lines.len() {
        return Err(AppError::unsupported(format!(
            "ambiguous insertion anchor: line {line_no} is outside the workflow."
        )));
    }
    let anchor = lines[line_no - 1];
    let (anchor_content, anchor_ending) = split_line_ending(anchor);
    let indent_len = anchor_content.len() - anchor_content.trim_start().len();
    let _indent = &anchor_content[..indent_len];
    if !anchor_content.trim_start().starts_with('-') {
        return Err(AppError::unsupported(format!(
            "ambiguous insertion anchor: step line {line_no} does not start with '-'."
        ))
        .with_next("format the selected step as a '- name:' YAML sequence item"));
    }
    let ending = if anchor_ending.is_empty() {
        if source.contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        }
    } else {
        anchor_ending
    };
    let mut out = String::new();
    for line in &lines[..line_no - 1] {
        out.push_str(line);
    }
    for block in block_lines {
        out.push_str(block);
        out.push_str(ending);
    }
    for line in &lines[line_no - 1..] {
        out.push_str(line);
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Unified diff (no reserialization)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OpKind {
    Equal,
    Delete,
    Insert,
}

#[derive(Debug, Clone)]
struct DiffOp<'a> {
    kind: OpKind,
    text: &'a str,
    old_line_no: usize,
    new_line_no: usize,
}

fn split_diff_lines(text: &str) -> (Vec<&str>, bool) {
    let ends = text.ends_with('\n');
    let mut lines: Vec<&str> = text.split('\n').collect();
    if ends {
        lines.pop();
    }
    (lines, ends)
}

fn diff_ops<'a>(old: &[&'a str], new: &[&'a str]) -> Vec<DiffOp<'a>> {
    let n = old.len();
    let m = new.len();
    let mut dp = vec![vec![0u32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i][j] = if old[i] == new[j] {
                dp[i + 1][j + 1] + 1
            } else {
                dp[i + 1][j].max(dp[i][j + 1])
            };
        }
    }
    let mut ops = Vec::with_capacity(n + m);
    let (mut i, mut j) = (0usize, 0usize);
    while i < n || j < m {
        if i < n && j < m && old[i] == new[j] {
            ops.push(DiffOp {
                kind: OpKind::Equal,
                text: old[i],
                old_line_no: i + 1,
                new_line_no: j + 1,
            });
            i += 1;
            j += 1;
        } else if i < n && (j == m || dp[i + 1][j] >= dp[i][j + 1]) {
            ops.push(DiffOp {
                kind: OpKind::Delete,
                text: old[i],
                old_line_no: i + 1,
                new_line_no: j + 1,
            });
            i += 1;
        } else {
            ops.push(DiffOp {
                kind: OpKind::Insert,
                text: new[j],
                old_line_no: i + 1,
                new_line_no: j + 1,
            });
            j += 1;
        }
    }
    ops
}

pub fn unified_diff(rel_path: &str, old_text: &str, new_text: &str) -> String {
    let (old_lines, old_ends_nl) = split_diff_lines(old_text);
    let (new_lines, new_ends_nl) = split_diff_lines(new_text);
    let ops = diff_ops(&old_lines, &new_lines);
    if !ops.iter().any(|op| op.kind != OpKind::Equal) {
        return String::new();
    }

    let context = 3usize;
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    for (idx, op) in ops.iter().enumerate() {
        if op.kind == OpKind::Equal {
            continue;
        }
        let start = idx.saturating_sub(context);
        let end = (idx + context + 1).min(ops.len());
        match ranges.last_mut() {
            Some((_, last_end)) if start <= *last_end => {
                *last_end = (*last_end).max(end);
            }
            _ => ranges.push((start, end)),
        }
    }

    let mut out = String::new();
    out.push_str(&format!("diff --git a/{rel_path} b/{rel_path}\n"));
    out.push_str(&format!("--- a/{rel_path}\n"));
    out.push_str(&format!("+++ b/{rel_path}\n"));
    for (start, end) in ranges {
        let old_before = ops[..start]
            .iter()
            .filter(|op| op.kind != OpKind::Insert)
            .count();
        let new_before = ops[..start]
            .iter()
            .filter(|op| op.kind != OpKind::Delete)
            .count();
        let old_count = ops[start..end]
            .iter()
            .filter(|op| op.kind != OpKind::Insert)
            .count();
        let new_count = ops[start..end]
            .iter()
            .filter(|op| op.kind != OpKind::Delete)
            .count();
        let old_start = if old_count == 0 {
            old_before
        } else {
            old_before + 1
        };
        let new_start = if new_count == 0 {
            new_before
        } else {
            new_before + 1
        };
        out.push_str(&format!(
            "@@ -{old_start},{old_count} +{new_start},{new_count} @@\n"
        ));
        for op in &ops[start..end] {
            let prefix = match op.kind {
                OpKind::Equal => ' ',
                OpKind::Delete => '-',
                OpKind::Insert => '+',
            };
            out.push(prefix);
            out.push_str(op.text);
            out.push('\n');
            if !old_ends_nl && op.kind != OpKind::Insert && op.old_line_no == old_lines.len() {
                out.push_str("\\ No newline at end of file\n");
            }
            if !new_ends_nl && op.kind != OpKind::Delete && op.new_line_no == new_lines.len() {
                out.push_str("\\ No newline at end of file\n");
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Validation
// ---------------------------------------------------------------------------

fn run_git_apply(cwd: &Path, args: &[&str]) -> AppResult<std::process::Output> {
    Command::new("git")
        .args(args)
        .current_dir(cwd)
        .output()
        .map_err(|e| {
            AppError::unsupported(format!(
                "git is required to validate a generated patch but could not be started: {e}"
            ))
            .with_next("install git on the machine generating the patch")
        })
}

pub fn validate_patch_with_git(
    workflow_path: &str,
    original: &str,
    patched: &str,
    patch_text: &str,
    job_id: &str,
    target_label: &str,
    expected_steps: &[StepSnapshot],
) -> AppResult<()> {
    validate_relative_path(workflow_path)?;
    if patch_text.is_empty() {
        return Err(AppError::unsupported(
            "internal error: cannot validate an empty patch as a change.",
        ));
    }
    let tmp = tempfile::Builder::new()
        .prefix("vestigium-patch-check-")
        .tempdir()
        .map_err(|e| AppError::internal(format!("cannot create temporary directory: {e}")))?;
    let target = tmp.path().join(workflow_path);
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| AppError::internal(format!("cannot create temp workflow dir: {e}")))?;
    }
    fs::write(&target, original)
        .map_err(|e| AppError::internal(format!("cannot write temp workflow: {e}")))?;
    let patch_path = tmp.path().join(".vestigium.patch");
    fs::write(&patch_path, patch_text)
        .map_err(|e| AppError::internal(format!("cannot write temp patch: {e}")))?;

    let check = run_git_apply(tmp.path(), &["apply", "--check", ".vestigium.patch"])?;
    if !check.status.success() {
        return Err(AppError::unsupported(format!(
            "generated patch failed git apply --check in a clean temporary copy: {}",
            String::from_utf8_lossy(&check.stderr).trim()
        ))
        .with_next("refresh the workflow anchor with vestigium init"));
    }
    let apply = run_git_apply(tmp.path(), &["apply", ".vestigium.patch"])?;
    if !apply.status.success() {
        return Err(AppError::unsupported(format!(
            "generated patch failed git apply in a clean temporary copy: {}",
            String::from_utf8_lossy(&apply.stderr).trim()
        )));
    }
    let applied = fs::read_to_string(&target)
        .map_err(|e| AppError::internal(format!("cannot read applied temp workflow: {e}")))?;
    if applied != patched {
        return Err(AppError::unsupported(
            "generated patch applied cleanly but did not reproduce the expected patched workflow bytes.",
        ));
    }
    let reparsed = parse_job(&applied, job_id)?;
    if reparsed.runner_label != target_label {
        return Err(AppError::unsupported(format!(
            "after applying the patch, runs-on is '{}' instead of '{target_label}'.",
            reparsed.runner_label
        )));
    }
    let actual: Vec<(String, Option<String>, Option<String>)> = reparsed
        .steps
        .iter()
        .map(|s| (s.name.clone(), s.uses.clone(), s.run.clone()))
        .collect();
    let expected: Vec<(String, Option<String>, Option<String>)> = expected_steps
        .iter()
        .map(|s| (s.name.clone(), s.uses.clone(), s.run.clone()))
        .collect();
    if actual != expected {
        return Err(AppError::unsupported(
            "after applying the patch, steps do not match the intended runner-label/setup-step change only.",
        ));
    }
    Ok(())
}

fn assert_minimal_patch(
    patch: &str,
    workflow_path: &str,
    old_label: &str,
    new_label: &str,
    setup_lines: &[String],
) -> AppResult<()> {
    let expected_header = format!("diff --git a/{workflow_path} b/{workflow_path}");
    let mut headers = 0usize;
    let mut added: Vec<String> = Vec::new();
    let mut removed: Vec<String> = Vec::new();
    for line in patch.lines() {
        if line.starts_with("diff --git ") {
            headers += 1;
            if line != expected_header {
                return Err(AppError::unsupported(format!(
                    "generated patch touches an unexpected file: {line}"
                )));
            }
        } else if line.starts_with("--- ")
            || line.starts_with("+++ ")
            || line.starts_with("@@")
            || line.starts_with('\\')
        {
            continue;
        } else if let Some(rest) = line.strip_prefix('+') {
            added.push(rest.to_string());
        } else if let Some(rest) = line.strip_prefix('-') {
            removed.push(rest.to_string());
        }
    }
    if headers != 1 {
        return Err(AppError::unsupported(
            "generated patch did not contain exactly one file header.",
        ));
    }
    if old_label != new_label {
        if removed.len() != 1 || !removed[0].contains("runs-on") || !removed[0].contains(old_label)
        {
            return Err(AppError::unsupported(
                "generated patch removed something other than the selected runs-on label.",
            ));
        }
        let runner_added = added.iter().filter(|l| l.contains("runs-on")).count();
        if runner_added != 1
            || !added
                .iter()
                .any(|l| l.contains("runs-on") && l.contains(new_label))
        {
            return Err(AppError::unsupported(
                "generated patch did not contain exactly the intended new runs-on label.",
            ));
        }
    } else if !removed.is_empty() {
        return Err(AppError::unsupported(
            "generated patch changed a line even though the runner label already matched.",
        ));
    }
    let mut added_non_runner: Vec<String> = added
        .into_iter()
        .filter(|l| !l.contains("runs-on"))
        .collect();
    if setup_lines.is_empty() {
        if !added_non_runner.is_empty() {
            return Err(AppError::unsupported(
                "generated patch added unexpected lines.",
            ));
        }
    } else {
        if added_non_runner != setup_lines {
            return Err(AppError::unsupported(
                "generated patch setup lines do not match the reviewed setup block exactly.",
            ));
        }
        added_non_runner.clear();
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Propose
// ---------------------------------------------------------------------------

fn setup_present_before(base: &JobBase, build_step_index: usize, packages: &[String]) -> bool {
    base.steps.iter().any(|step| {
        step.index < build_step_index
            && step
                .run
                .as_deref()
                .map(|run| {
                    let has_install = run.contains("apt-get install")
                        || run.contains("apt install")
                        || run.contains("apt-get -y install");
                    has_install
                        && packages.iter().all(|pkg| {
                            run.split_whitespace().any(|tok| {
                                let tok = tok.trim_matches(|c: char| {
                                    !c.is_ascii_alphanumeric()
                                        && c != '-'
                                        && c != '.'
                                        && c != '+'
                                        && c != '_'
                                });
                                tok == pkg || tok.starts_with(&format!("{pkg}="))
                            })
                        })
                })
                .unwrap_or(false)
    })
}

fn construct_job_view(base: &JobBase, selected: &StepSnapshot) -> JobView {
    JobView {
        job_id: base.job_id.clone(),
        job_name: base.job_name.clone(),
        runner_label: base.runner_label.clone(),
        runner_line: base.runner_line,
        job_start_line: base.job_start_line,
        job_end_line: base.job_end_line,
        steps: base.steps.clone(),
        selected: selected.clone(),
    }
}

fn render_image_recipe(target_label: &str, packages: &[String], notes: &[String]) -> String {
    let mut out = String::new();
    out.push_str("#!/usr/bin/env bash\n");
    out.push_str("# Vestigium managed-image prerequisite fragment (review only; not applied automatically).\n");
    out.push_str(&format!("# Target runner label: {target_label}\n"));
    for note in notes {
        out.push_str(&format!("# Package source: {note}\n"));
    }
    out.push_str("set -euo pipefail\n");
    out.push_str("if [ \"$(id -u)\" -ne 0 ]; then\n");
    out.push_str("  echo \"Run this fragment as root while building the target image.\" >&2\n");
    out.push_str("  exit 1\n");
    out.push_str("fi\n");
    out.push_str("apt-get update\n");
    out.push_str(&format!(
        "apt-get install -y --no-install-recommends {}\n",
        packages.join(" ")
    ));
    out
}

fn load_migration(migration_dir: &Path) -> AppResult<(Manifest, crate::evidence::FindingsFile)> {
    let manifest_path = migration_dir.join("manifest.json");
    let findings_path = migration_dir.join("findings.json");
    let manifest: Manifest = read_json(&manifest_path, "migration manifest")?;
    manifest.validate_schema("migration manifest")?;
    let findings: crate::evidence::FindingsFile = read_json(&findings_path, "findings")?;
    crate::evidence::validate_findings_schema(&findings, "findings")?;
    let findings_bytes = fs::read(&findings_path)
        .map_err(|e| AppError::internal(format!("cannot read findings.json: {e}")))?;
    if sha256_hex(&findings_bytes) != manifest.findings_sha256 {
        return Err(AppError::unsupported(
            "migration directory integrity check failed: findings.json does not match manifest.findings_sha256.",
        )
        .with_next("rerun vestigium compare to regenerate the migration directory"));
    }
    Ok((manifest, findings))
}

pub fn propose(opts: &ProposeOptions) -> AppResult<ProposeOutcome> {
    if opts.fix_mode != FIX_MODE_WORKFLOW && opts.fix_mode != FIX_MODE_IMAGE {
        return Err(AppError::usage(format!(
            "unknown --fix mode '{}'; use '{}' or '{}'.",
            opts.fix_mode, FIX_MODE_WORKFLOW, FIX_MODE_IMAGE
        )));
    }
    support_target_label(&opts.target)?;
    let (mut manifest, mut findings) = load_migration(&opts.migration_dir)?;
    let source = &manifest.records.source;
    let target = &manifest.records.target;
    let source_workflow = source.workflow.as_ref().ok_or_else(|| {
        AppError::unsupported(
            "source record has no workflow identity; run vestigium init and recapture.",
        )
    })?;
    let source_step = source.selected_step.as_ref().ok_or_else(|| {
        AppError::unsupported(
            "source record has no selected step; run vestigium init and recapture.",
        )
    })?;
    let _ = target;

    let mut fix = prepare_fix(&findings.findings, source)?;
    fix.target_label = opts.target.clone();
    fix.package_source_notes = package_source_notes(&fix.packages);

    let workflow_path = source_workflow.path.clone();
    validate_relative_path(&workflow_path)?;
    let workflow_bytes = fs::read(&workflow_path).map_err(|e| {
        AppError::unsupported(format!(
            "cannot read workflow '{}' while proposing a patch: {e}",
            workflow_path
        ))
        .with_next("run vestigium propose from the repository root checkout")
    })?;
    let source_text = String::from_utf8(workflow_bytes.clone()).map_err(|_| {
        AppError::unsupported(format!("workflow '{workflow_path}' is not valid UTF-8."))
    })?;
    let current_sha = sha256_hex(&workflow_bytes);

    if current_sha != source_workflow.sha256 {
        // Idempotence check: if the current file already has the target label
        // and setup, the second proposal is empty. Otherwise the anchor is stale.
        let base = parse_job(&source_text, &source_workflow.job_id)?;
        let build_step = base
            .steps
            .iter()
            .find(|s| {
                s.name == source_step.name && s.run.as_deref() == Some(source_step.run.as_str())
            })
            .cloned();
        let setup_ok = opts.fix_mode == FIX_MODE_IMAGE
            || build_step
                .as_ref()
                .map(|s| setup_present_before(&base, s.index, &fix.packages))
                .unwrap_or(false);
        if base.runner_label == opts.target && setup_ok {
            write_patch_file(&opts.out, b"")?;
            let empty_sha = sha256_hex(b"");
            return Ok(ProposeOutcome {
                patch_path: opts.out.clone(),
                sha256: empty_sha,
                empty: true,
                mode: opts.fix_mode.clone(),
                manual_workflow: None,
                image_recipe: None,
            });
        }
        return Err(AppError::unsupported(format!(
            "workflow '{workflow_path}' has changed since the source capture (expected sha256 {}, found {}); refusing to patch a stale anchor.",
            short(&source_workflow.sha256),
            short(&current_sha)
        ))
        .with_next("restore the captured workflow baseline or rerun vestigium init and capture"));
    }

    let base = parse_job(&source_text, &source_workflow.job_id)?;
    if base.runner_label != source_workflow.runner_label {
        return Err(AppError::unsupported(format!(
            "workflow '{workflow_path}' runs-on '{}' does not match the captured source label '{}'.",
            base.runner_label, source_workflow.runner_label
        )));
    }
    let build_step = base
        .steps
        .iter()
        .find(|s| s.name == source_step.name && s.run.as_deref() == Some(source_step.run.as_str()))
        .cloned()
        .ok_or_else(|| {
            AppError::unsupported(format!(
                "cannot find the captured build step ({}: {}) in '{}'.",
                source_step.name, source_step.run, workflow_path
            ))
            .with_next("rerun vestigium init on the captured workflow")
        })?;

    let setup_needed = opts.fix_mode == FIX_MODE_WORKFLOW
        && !setup_present_before(&base, build_step.index, &fix.packages);
    let label_needed = base.runner_label != opts.target;

    if !setup_needed && !label_needed {
        write_patch_file(&opts.out, b"")?;
        return Ok(ProposeOutcome {
            patch_path: opts.out.clone(),
            sha256: sha256_hex(b""),
            empty: true,
            mode: opts.fix_mode.clone(),
            manual_workflow: None,
            image_recipe: None,
        });
    }

    let mut patched = source_text.clone();
    let setup_lines;
    if label_needed {
        let (next, _line) = replace_runner_label_line(
            &patched,
            base.runner_line,
            &base.runner_label,
            &opts.target,
        )?;
        patched = next;
    }
    if setup_needed {
        let indent_len = source_text
            .split_inclusive('\n')
            .nth(build_step.start_line.saturating_sub(1))
            .map(|l| l.len() - l.trim_start().len())
            .unwrap_or(0);
        let indent = " ".repeat(indent_len);
        setup_lines = setup_block_lines(&indent, &fix.packages);
        patched = insert_before_line(&patched, build_step.start_line, &setup_lines)?;
    } else {
        setup_lines = Vec::new();
    }

    let patch_text = unified_diff(&workflow_path, &source_text, &patched);
    if patch_text.is_empty() {
        return Err(AppError::internal(
            "patch generation produced no diff despite a required change.",
        ));
    }
    assert_minimal_patch(
        &patch_text,
        &workflow_path,
        &base.runner_label,
        &opts.target,
        &setup_lines,
    )?;

    // Expected step list: original steps, with the setup step inserted before
    // the build step in workflow mode.
    let mut expected_steps: Vec<StepSnapshot> = base.steps.clone();
    if setup_needed {
        let pos = build_step.index - 1;
        expected_steps.insert(
            pos,
            StepSnapshot {
                index: build_step.index,
                name: if fix.packages.len() == 1 {
                    format!("Ensure {} is available", fix.packages[0])
                } else {
                    "Ensure build prerequisites are available".into()
                },
                uses: None,
                run: Some(format!(
                    "{}\n",
                    setup_lines
                        .iter()
                        .skip(2)
                        .map(|l| l.trim_start().to_string())
                        .collect::<Vec<_>>()
                        .join("\n")
                )),
                with: BTreeMap::new(),
                has_if: false,
                start_line: build_step.start_line,
                end_line: build_step.start_line,
            },
        );
        for (i, step) in expected_steps.iter_mut().enumerate() {
            step.index = i + 1;
        }
    }
    validate_patch_with_git(
        &workflow_path,
        &source_text,
        &patched,
        &patch_text,
        &source_workflow.job_id,
        &opts.target,
        &expected_steps,
    )?;

    // A second proposal against the patched file must be empty.
    let patched_base = parse_job(&patched, &source_workflow.job_id)?;
    let patched_build = patched_base
        .steps
        .iter()
        .find(|s| s.name == source_step.name && s.run.as_deref() == Some(source_step.run.as_str()))
        .ok_or_else(|| AppError::internal("patched workflow lost the selected build step."))?;
    let second_setup_needed = opts.fix_mode == FIX_MODE_WORKFLOW
        && !setup_present_before(&patched_base, patched_build.index, &fix.packages);
    let second_label_needed = patched_base.runner_label != opts.target;
    if second_setup_needed || second_label_needed {
        return Err(AppError::internal(
            "second proposal against the patched workflow would not be empty.",
        ));
    }

    let patch_sha = sha256_hex(patch_text.as_bytes());
    write_patch_file(&opts.out, patch_text.as_bytes())?;

    // Manual verification workflow and optional image recipe.
    let build_view = construct_job_view(&base, &build_step);
    let manual_text =
        render_manual_workflow(&build_view, &opts.target, &fix.packages, &opts.fix_mode);
    let manual_sha = sha256_hex(manual_text.as_bytes());
    let image_recipe_text = if opts.fix_mode == FIX_MODE_IMAGE {
        Some(render_image_recipe(
            &opts.target,
            &fix.packages,
            &fix.package_source_notes,
        ))
    } else {
        None
    };
    let image_recipe_sha = image_recipe_text.as_ref().map(|t| sha256_hex(t.as_bytes()));

    let patch_ref = PatchRef {
        file_name: basename(&opts.out),
        sha256: patch_sha.clone(),
        mode: opts.fix_mode.clone(),
        source_runner_label: base.runner_label.clone(),
        target_runner_label: opts.target.clone(),
        tools: fix.tools.clone(),
        packages: fix.packages.clone(),
        package_source_notes: fix.package_source_notes.clone(),
        empty: false,
        source_workflow_sha256: Some(source_workflow.sha256.clone()),
        patched_workflow_sha256: Some(sha256_hex(patched.as_bytes())),
    };
    let candidate_fix = CandidateFix {
        mode: opts.fix_mode.clone(),
        target_runner_label: opts.target.clone(),
        source_runner_label: base.runner_label.clone(),
        tools: fix.tools.clone(),
        packages: fix.packages.clone(),
        package_source_notes: fix.package_source_notes.clone(),
        patch: Some(patch_ref.clone()),
        image_recipe: image_recipe_sha.as_ref().map(|sha| FileRef {
            file_name: IMAGE_RECIPE_NAME.into(),
            sha256: sha.clone(),
        }),
        manual_workflow: Some(FileRef {
            file_name: MANUAL_WORKFLOW_NAME.into(),
            sha256: manual_sha.clone(),
        }),
    };
    findings.candidate_fix = Some(candidate_fix.clone());
    findings.generated_at = now_utc();
    for finding in findings.findings.iter_mut().filter(|f| f.patchable) {
        finding.proposed_change.kind = opts.fix_mode.clone();
        finding.proposed_change.description = format!(
            "Apply '{}' via the candidate patch ({}): runner label {} -> {}; packages: {}.",
            opts.fix_mode,
            basename(&opts.out),
            base.runner_label,
            opts.target,
            fix.packages.join(", ")
        );
    }

    let findings_bytes = json_bytes_pretty(&findings)?;
    let findings_sha = sha256_hex(&findings_bytes);
    let report_html = render_report(
        &manifest,
        &findings,
        Some(&patch_text),
        image_recipe_text.as_deref(),
    );
    let report_bytes = report_html.into_bytes();
    let report_sha = sha256_hex(&report_bytes);

    manifest.generated_at = now_utc();
    manifest.candidate_fix = Some(candidate_fix);
    manifest.findings_sha256 = findings_sha.clone();
    manifest.report_sha256 = report_sha.clone();
    manifest.content_hashes.clear();
    manifest
        .content_hashes
        .insert("findings.json".into(), findings_sha);
    manifest
        .content_hashes
        .insert("report.html".into(), report_sha);
    manifest
        .content_hashes
        .insert("candidate.patch".into(), patch_sha.clone());
    manifest
        .content_hashes
        .insert("manual-verify.yml".into(), manual_sha);
    if let Some(sha) = &image_recipe_sha {
        manifest
            .content_hashes
            .insert(IMAGE_RECIPE_NAME.into(), sha.clone());
    }
    let manifest_bytes = json_bytes_pretty(&manifest)?;

    let mut files: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    files.insert("findings.json".into(), findings_bytes);
    files.insert("report.html".into(), report_bytes);
    files.insert(MANUAL_WORKFLOW_NAME.into(), manual_text.into_bytes());
    if let Some(ref recipe) = image_recipe_text {
        files.insert(IMAGE_RECIPE_NAME.into(), recipe.as_bytes().to_vec());
    }
    files.insert("manifest.json".into(), manifest_bytes);
    write_report_dir(&opts.migration_dir, &files)?;

    Ok(ProposeOutcome {
        patch_path: opts.out.clone(),
        sha256: patch_sha,
        empty: false,
        mode: opts.fix_mode.clone(),
        manual_workflow: Some(opts.migration_dir.join(MANUAL_WORKFLOW_NAME)),
        image_recipe: image_recipe_text
            .as_ref()
            .map(|_| opts.migration_dir.join(IMAGE_RECIPE_NAME)),
    })
}

fn short(value: &str) -> String {
    value.chars().take(12).collect()
}

/// Used by verification: re-check that a patch contains only the declared
/// runner-label change and allowlisted setup block.
pub fn validate_declared_patch(
    patch: &str,
    patch_ref: &PatchRef,
    workflow_path: &str,
) -> AppResult<()> {
    if patch_ref.empty {
        return Ok(());
    }
    let mut removed: Vec<String> = Vec::new();
    let mut added: Vec<String> = Vec::new();
    let mut headers = 0usize;
    let expected_header = format!("diff --git a/{workflow_path} b/{workflow_path}");
    for line in patch.lines() {
        if line.starts_with("diff --git ") {
            headers += 1;
            if line != expected_header {
                return Err(AppError::verification(format!(
                    "candidate patch touches a different file than the declared workflow '{workflow_path}'."
                )));
            }
        } else if line.starts_with("--- ")
            || line.starts_with("+++ ")
            || line.starts_with("@@")
            || line.starts_with('\\')
        {
            continue;
        } else if let Some(rest) = line.strip_prefix('+') {
            added.push(rest.to_string());
        } else if let Some(rest) = line.strip_prefix('-') {
            removed.push(rest.to_string());
        }
    }
    if headers != 1 {
        return Err(AppError::verification(
            "candidate patch must touch exactly the declared workflow file.",
        ));
    }
    let label_changed = patch_ref.source_runner_label != patch_ref.target_runner_label;
    if label_changed {
        if removed.len() != 1
            || !removed[0].contains("runs-on")
            || !removed[0].contains(&patch_ref.source_runner_label)
        {
            return Err(AppError::verification(
                "candidate patch does not remove exactly the declared source runner label.",
            ));
        }
        if added.iter().filter(|l| l.contains("runs-on")).count() != 1
            || !added
                .iter()
                .any(|l| l.contains("runs-on") && l.contains(&patch_ref.target_runner_label))
        {
            return Err(AppError::verification(
                "candidate patch does not add exactly the declared target runner label.",
            ));
        }
    } else if !removed.is_empty() || added.iter().any(|l| l.contains("runs-on")) {
        return Err(AppError::verification(
            "candidate patch changes runs-on although no label change was declared.",
        ));
    }

    let setup_added: Vec<String> = added
        .into_iter()
        .filter(|l| !l.contains("runs-on"))
        .map(|l| l.trim_start().to_string())
        .collect();
    if patch_ref.packages.is_empty() || patch_ref.tools.is_empty() {
        return Err(AppError::verification(
            "candidate patch does not declare an allowlisted package/tool.",
        ));
    }
    if patch_ref.mode == FIX_MODE_WORKFLOW {
        let pkgs = patch_ref.packages.join(" ");
        let title = if patch_ref.packages.len() == 1 {
            format!("- name: Ensure {} is available", patch_ref.packages[0])
        } else {
            "- name: Ensure build prerequisites are available".to_string()
        };
        let expected_setup = vec![
            title,
            "run: |".to_string(),
            "sudo apt-get update".to_string(),
            format!("sudo apt-get install -y --no-install-recommends {pkgs}"),
        ];
        if setup_added != expected_setup {
            return Err(AppError::verification(
                "candidate workflow patch does not contain exactly the declared allowlisted setup block and nothing else.",
            ));
        }
    } else if !setup_added.is_empty() {
        return Err(AppError::verification(
            "image-prerequisite mode must not add a package setup step to the workflow.",
        ));
    }

    // Ensure every declared package is in the closed allowlist.
    for package in &patch_ref.packages {
        if spec_for_package(package).is_none() {
            return Err(AppError::verification(format!(
                "candidate patch package '{package}' is not in the closed allowlist."
            )));
        }
    }
    for tool in &patch_ref.tools {
        if spec_for_tool(tool).is_none() {
            return Err(AppError::verification(format!(
                "candidate patch tool '{tool}' is not in the closed allowlist."
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = include_str!("../../examples/static-site/.github/workflows/pages.yml");

    #[test]
    fn runner_label_replacement_preserves_comments_and_line_endings() {
        let src = "jobs:\r\n  deploy:\r\n    runs-on: 'ubuntu-22.04' # old image\r\n    steps:\r\n      - name: Build\r\n        run: make\r\n";
        let (out, _) = replace_runner_label_line(src, 3, "ubuntu-22.04", "ubuntu-26.04").unwrap();
        assert!(out.contains("    runs-on: 'ubuntu-26.04' # old image\r\n"));
        assert!(out.ends_with("run: make\r\n"));
    }

    #[test]
    fn ambiguous_runner_line_is_refused() {
        let err = replace_scalar_on_line(
            "    runs-on: ubuntu-22.04 ubuntu-24.04",
            "ubuntu-22.04",
            "ubuntu-26.04",
        )
        .unwrap_err();
        assert_eq!(err.code, 3);
        let err2 = replace_scalar_on_line(
            "    runs-on: ${{ matrix.os }}",
            "ubuntu-22.04",
            "ubuntu-26.04",
        )
        .unwrap_err();
        assert_eq!(err2.code, 3);
    }

    #[test]
    fn setup_block_is_inserted_with_matching_indent() {
        let inserted = insert_before_line(
            SAMPLE,
            24,
            &setup_block_lines("      ", &["rsync".to_string()]),
        )
        .unwrap();
        assert!(inserted.contains("      - name: Ensure rsync is available\n        run: |\n          sudo apt-get update\n          sudo apt-get install -y --no-install-recommends rsync\n      - name: Build site\n"));
    }

    #[test]
    fn unified_diff_is_minimal_and_applies() {
        let mut patched = SAMPLE.replacen("runs-on: ubuntu-22.04", "runs-on: ubuntu-26.04", 1);
        patched = insert_before_line(
            &patched,
            24,
            &setup_block_lines("      ", &["rsync".to_string()]),
        )
        .unwrap();
        let diff = unified_diff(".github/workflows/pages.yml", SAMPLE, &patched);
        assert!(diff.starts_with(
            "diff --git a/.github/workflows/pages.yml b/.github/workflows/pages.yml\n"
        ));
        assert!(diff.contains("-    runs-on: ubuntu-22.04"));
        assert!(diff.contains("+    runs-on: ubuntu-26.04"));
        assert!(diff.contains("+      - name: Ensure rsync is available"));
        let setup = setup_block_lines("      ", &["rsync".to_string()]);
        assert_minimal_patch(
            &diff,
            ".github/workflows/pages.yml",
            "ubuntu-22.04",
            "ubuntu-26.04",
            &setup,
        )
        .unwrap();
    }

    #[test]
    fn package_source_notes_distinguish_main_and_universe() {
        let notes = package_source_notes(&["rsync".into(), "jq".into()]);
        assert!(notes[0].contains("component 'main'"));
        assert!(notes[1].contains("universe"));
    }

    #[test]
    fn target_label_allowlist_is_closed() {
        assert!(support_target_label("ubuntu-26.04").is_ok());
        assert_eq!(support_target_label("ubuntu-latest").unwrap_err().code, 3);
        assert_eq!(support_target_label("macos-15").unwrap_err().code, 3);
    }
}
