//! Undertow v1 export importer.
//!
//! The contract is pinned in `fixtures/undertow-export-v1.json` and tested in
//! `tests/undertow.rs`. No real Undertow deployment was available in this
//! environment, so the fixture is explicitly separated from a real export.
//!
//! Privacy defaults:
//! - raw paths are never copied into the record (only executable basenames)
//! - a failed file open is a clue, never a dependency finding
//! - per-run `ext:` digests are opaque and never matched across runs
//! - imported evidence is never described as independently authenticated

use crate::error::{AppError, AppResult};
use crate::evidence::{
    CaptureCompleteness, ChildResult, CommandInfo, Diagnostic, EnvironmentInfo, ImportInfo,
    RawLogInfo, RepositoryInfo, Role, RunRecord, SelectedStep, TrackedChanges, WorkflowInfo,
    CONFIG_REL_PATH, SCHEMA_RUN, SCHEMA_UNDERTOW_EXPORT,
};
use crate::inventory::{imported_tool_checks, spec_for_tool};
use crate::util::{
    atomic_write, basename, command_fingerprint, display_command, json_bytes_pretty, now_utc,
    redact_argv, sha256_hex,
};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct ImportOptions {
    pub role: Role,
    pub export_path: PathBuf,
    pub out_path: PathBuf,
    pub raw_logs: bool,
}

#[derive(Debug)]
pub struct ImportOutcome {
    pub record: RunRecord,
    pub exit_code: i32,
    pub raw_log_path: Option<PathBuf>,
}

#[derive(Debug, Deserialize)]
struct UndertowPlatform {
    #[serde(default)]
    os: Option<String>,
    #[serde(default)]
    os_version: Option<String>,
    #[serde(default)]
    os_pretty_name: Option<String>,
    #[serde(default)]
    architecture: Option<String>,
    #[serde(default)]
    image: Option<String>,
}

#[derive(Debug, Deserialize)]
struct UndertowRepository {
    #[serde(default)]
    revision: Option<String>,
    #[serde(default)]
    tracked_changes: Option<String>,
}

#[derive(Debug, Deserialize)]
struct UndertowTracer {
    #[serde(default)]
    blocked: bool,
    #[serde(default)]
    truncated: bool,
}

#[derive(Debug, Deserialize)]
struct UndertowEvent {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    exe: Option<String>,
    #[serde(default)]
    argv: Option<Vec<String>>,
    #[serde(default)]
    path: Option<String>,
    #[serde(default)]
    result: Option<String>,
}

#[derive(Debug, Deserialize)]
struct UndertowExportV1 {
    schema_version: String,
    #[serde(default)]
    run_id: Option<String>,
    #[serde(default)]
    timestamp: Option<String>,
    #[serde(default)]
    duration_ms: Option<u64>,
    #[serde(default)]
    platform: Option<UndertowPlatform>,
    #[serde(default)]
    repository: Option<UndertowRepository>,
    #[serde(default)]
    command: Option<Vec<String>>,
    #[serde(default)]
    build_input_digest: Option<String>,
    #[serde(default)]
    exit_code: Option<i32>,
    #[serde(default)]
    events: Vec<UndertowEvent>,
    #[serde(default)]
    complete: Option<bool>,
    #[serde(default)]
    tracer: Option<UndertowTracer>,
    #[serde(default)]
    runner_kind: Option<String>,
    #[serde(default)]
    image_identifier: Option<String>,
    #[serde(default)]
    output_checks: Option<Vec<crate::evidence::OutputCheck>>,
    #[serde(default)]
    stdout: Option<String>,
    #[serde(default)]
    stderr: Option<String>,
    #[serde(default)]
    diagnostics: Option<Vec<UndertowDiagnostic>>,
}

#[derive(Debug, Deserialize)]
struct UndertowDiagnostic {
    code: String,
    #[serde(default)]
    tool: Option<String>,
}

fn safe_basename_token(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.starts_with("ext:") {
        return None;
    }
    let base = Path::new(trimmed)
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    if base.is_empty()
        || base.len() > 80
        || !base
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '+'))
    {
        return None;
    }
    Some(base)
}

pub fn import_undertow(opts: &ImportOptions) -> AppResult<ImportOutcome> {
    crate::capture::install_signal_handlers();
    let bytes = fs::read(&opts.export_path).map_err(|e| {
        AppError::unsupported(format!(
            "cannot read Undertow export at '{}': {e}",
            opts.export_path.display()
        ))
        .with_next("check the export path and rerun vestigium import-undertow")
    })?;
    let export_sha = sha256_hex(&bytes);
    let export: UndertowExportV1 = serde_json::from_slice(&bytes).map_err(|e| {
        AppError::unsupported(format!(
            "cannot parse Undertow export at '{}': {e}",
            opts.export_path.display()
        ))
        .with_next("provide an Undertow v1 JSON export (schema_version: undertow.export.v1)")
    })?;
    if export.schema_version != SCHEMA_UNDERTOW_EXPORT {
        return Err(AppError::unsupported(format!(
            "Undertow export schema '{}' is unsupported; expected '{SCHEMA_UNDERTOW_EXPORT}'.",
            export.schema_version
        ))
        .with_next("export Undertow v1 evidence or use vestigium capture directly"));
    }

    let mut gaps: Vec<String> = Vec::new();
    let mut origins: BTreeMap<String, String> = BTreeMap::new();
    origins.insert("role".into(), "operator-argument:--role".into());
    origins.insert("import".into(), "file:undertow.export.v1".into());
    origins.insert("command".into(), "imported:undertow.command".into());
    origins.insert("repository".into(), "imported:undertow.repository".into());
    origins.insert("environment".into(), "imported:undertow.platform".into());
    origins.insert("tools".into(), "imported:undertow.events+allowlist".into());
    origins.insert("child".into(), "imported:undertow.exit_code".into());
    origins.insert("outputs".into(), "imported:undertow.output_checks".into());
    origins.insert(
        "diagnostics".into(),
        "imported:undertow.events+diagnostics".into(),
    );

    let mut executed: HashSet<String> = HashSet::new();
    let mut executed_tools: BTreeSet<String> = BTreeSet::new();
    let mut failed_execs: Vec<String> = Vec::new();
    let mut failed_open_count: usize = 0;
    let mut opaque_ext_count: usize = 0;

    let note_ext = |value: &str, count: &mut usize| {
        if value.trim().starts_with("ext:") {
            *count += 1;
            true
        } else {
            false
        }
    };

    for event in &export.events {
        if let Some(p) = &event.exe {
            note_ext(p, &mut opaque_ext_count);
        }
        if let Some(p) = &event.path {
            note_ext(p, &mut opaque_ext_count);
        }
        if let Some(argv) = &event.argv {
            for a in argv {
                note_ext(a, &mut opaque_ext_count);
            }
        }
        match event.kind.as_str() {
            "exec" => {
                let exe_token = event.exe.as_deref().or_else(|| {
                    event
                        .argv
                        .as_ref()
                        .and_then(|a| a.first().map(String::as_str))
                });
                let Some(token) = exe_token else { continue };
                if token.trim().starts_with("ext:") {
                    continue;
                }
                let Some(base) = safe_basename_token(token) else {
                    continue;
                };
                let ok = event
                    .result
                    .as_deref()
                    .map(|r| r.eq_ignore_ascii_case("success") || r == "0")
                    .unwrap_or(false);
                if ok {
                    executed.insert(base.clone());
                    executed_tools.insert(base);
                } else {
                    failed_execs.push(base);
                }
            }
            "open" => {
                let ok = event
                    .result
                    .as_deref()
                    .map(|r| r.eq_ignore_ascii_case("success"))
                    .unwrap_or(false);
                if !ok {
                    failed_open_count += 1;
                }
            }
            _ => {}
        }
    }

    let tools = imported_tool_checks(&executed, &mut gaps);

    let mut diagnostics: Vec<Diagnostic> = Vec::new();
    if let Some(imported) = &export.diagnostics {
        for d in imported {
            if d.code.len() <= 64
                && d.code
                    .chars()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_' || c == '-')
            {
                diagnostics.push(Diagnostic {
                    code: d.code.clone(),
                    tool: d
                        .tool
                        .as_deref()
                        .and_then(spec_for_tool)
                        .map(|s| s.tool.to_string()),
                    message: "Imported diagnostic code from Undertow export.".into(),
                });
            } else {
                gaps.push("An imported diagnostic code was ignored because it was not a safe uppercase code.".into());
            }
        }
    }
    for failed in failed_execs {
        if let Some(spec) = spec_for_tool(&failed) {
            if !executed.contains(spec.tool) {
                let diag = Diagnostic {
                    code: "EXEC_FAILED".into(),
                    tool: Some(spec.tool.to_string()),
                    message: format!(
                        "Imported Undertow exec event for '{}' did not report success; no successful exec event was observed for it.",
                        spec.tool
                    ),
                };
                if !diagnostics
                    .iter()
                    .any(|d| d.code == diag.code && d.tool == diag.tool)
                {
                    diagnostics.push(diag);
                }
            }
        }
    }

    let tracer_blocked = export.tracer.as_ref().map(|t| t.blocked).unwrap_or(false);
    let tracer_truncated = export.tracer.as_ref().map(|t| t.truncated).unwrap_or(false);
    let complete = export.complete.unwrap_or(true) && !tracer_blocked && !tracer_truncated;

    if tracer_blocked {
        gaps.push("Undertow tracer was blocked or denied; rerun with tracing permitted or use direct vestigium capture on the target.".into());
    }
    if tracer_truncated {
        gaps.push("Undertow export was truncated; rerun with a complete export or use direct vestigium capture on the target.".into());
    }
    if export.complete == Some(false) && !tracer_blocked && !tracer_truncated {
        gaps.push("Undertow export marked itself incomplete; rerun the export or use direct vestigium capture.".into());
    }
    if failed_open_count > 0 {
        gaps.push(format!(
            "{failed_open_count} failed file-open event(s) were treated as clues only, not as dependency evidence."
        ));
    }
    if opaque_ext_count > 0 {
        gaps.push(format!(
            "{opaque_ext_count} opaque per-run ext: path digest(s) were not matched to packages or across runs; allowlisted tool names were used instead."
        ));
    }
    gaps.push("Imported from an Undertow v1 export; this evidence is not independently authenticated and no portable package probes were run on the exporting host.".into());

    let command = match &export.command {
        Some(argv) if !argv.is_empty() => {
            let normalized = crate::util::normalized_argv(argv);
            let redacted = redact_argv(&normalized);
            CommandInfo {
                display: display_command(&redacted),
                redacted_argv: redacted,
                fingerprint: Some(command_fingerprint(argv)),
            }
        }
        _ => {
            gaps.push("Undertow export did not include the executed argv; command fingerprint is missing.".into());
            CommandInfo {
                redacted_argv: Vec::new(),
                display: "(command missing from export)".into(),
                fingerprint: None,
            }
        }
    };

    let platform = export.platform.as_ref();
    let os_id = platform
        .and_then(|p| p.os.clone())
        .unwrap_or_else(|| "unknown".into());
    let os_version_id = platform
        .and_then(|p| p.os_version.clone())
        .unwrap_or_else(|| "unknown".into());
    let os_pretty_name = platform
        .and_then(|p| p.os_pretty_name.clone())
        .or_else(|| platform.and_then(|p| p.os.clone()))
        .unwrap_or_else(|| "unknown".into());
    let architecture = platform
        .and_then(|p| p.architecture.clone())
        .unwrap_or_else(|| "unknown".into());
    if platform.is_none() {
        gaps.push("Undertow export did not include platform details; OS release and architecture are unknown.".into());
    }
    let runner_kind = match export.runner_kind.as_deref() {
        Some("github-hosted") => "github-hosted".to_string(),
        Some("emulated") => "emulated".to_string(),
        Some("local") => "local".to_string(),
        _ => "imported".to_string(),
    };
    let image_identifier = export
        .image_identifier
        .clone()
        .or_else(|| platform.and_then(|p| p.image.clone()))
        .filter(|s| !s.trim().is_empty())
        .map(|s| crate::util::redact_token(s.trim()));
    let mut env_origin = BTreeMap::new();
    env_origin.insert("os_release".into(), "imported:undertow.platform".into());
    env_origin.insert("architecture".into(), "imported:undertow.platform".into());
    env_origin.insert("runner_kind".into(), "imported:undertow.runner_kind".into());
    env_origin.insert(
        "image_identifier".into(),
        "imported:undertow.platform.image".into(),
    );
    let environment = EnvironmentInfo {
        os_id,
        os_version_id,
        os_pretty_name,
        architecture,
        runner_kind,
        image_identifier,
        evidence_origin: env_origin,
    };

    let repository = match &export.repository {
        Some(r) => RepositoryInfo {
            revision: r.revision.clone(),
            tracked_changes: TrackedChanges {
                status: r
                    .tracked_changes
                    .clone()
                    .unwrap_or_else(|| "unknown".into()),
                changed_files: Vec::new(),
            },
        },
        None => {
            gaps.push("Undertow export did not include repository revision; baseline identity is unknown.".into());
            RepositoryInfo {
                revision: None,
                tracked_changes: TrackedChanges {
                    status: "unknown".into(),
                    changed_files: Vec::new(),
                },
            }
        }
    };
    if export.build_input_digest.is_none() {
        gaps.push("Undertow export did not include a build input digest; baseline comparison will be incomplete.".into());
    }

    let output_checks = export.output_checks.unwrap_or_default();
    if output_checks.is_empty() {
        gaps.push("Undertow export did not include declared output checks; artifact equivalence cannot be verified from this record.".into());
    }

    // If the operator has already run `vestigium init` in this checkout, use
    // its workflow identity so imported records participate in the same
    // compare/verify journey as direct captures. This is local configuration,
    // not authenticated evidence from the exporting host.
    let local_config = {
        let config_path = Path::new(CONFIG_REL_PATH);
        if config_path.exists() {
            Some(crate::workflow::load_config(config_path)?)
        } else {
            None
        }
    };
    let workflow = local_config.as_ref().map(|cfg| WorkflowInfo {
        path: cfg.workflow_path.clone(),
        sha256: cfg.workflow_sha256.clone(),
        job_id: cfg.job_id.clone(),
        job_name: cfg.job_name.clone(),
        runner_label: cfg.runner_label.clone(),
    });
    let selected_step = local_config.as_ref().map(|cfg| SelectedStep {
        index: cfg.step_index,
        name: cfg.step_name.clone(),
        run: cfg.step_run.clone(),
        output_dirs: cfg.output_dirs.clone(),
        output_excludes: cfg.output_excludes.clone(),
        job_line_start: cfg.job_line_start,
        job_line_end: cfg.job_line_end,
        runner_line: cfg.runner_line,
        build_step_line: cfg.build_step_line,
    });
    if local_config.is_some() {
        origins.insert(
            "workflow".into(),
            format!("local-config:{}", CONFIG_REL_PATH),
        );
        origins.insert(
            "selected_step".into(),
            format!("local-config:{}", CONFIG_REL_PATH),
        );
    } else {
        gaps.push(
            "No .vestigium/config.json was found; imported workflow identity and selected step are absent."
                .into(),
        );
    }

    let raw_log_path = if opts.raw_logs {
        let mut p = opts.out_path.as_os_str().to_os_string();
        p.push(".raw.log");
        Some(PathBuf::from(p))
    } else {
        None
    };
    let mut raw_logs = RawLogInfo::default();
    if let Some(path) = &raw_log_path {
        let mut content = Vec::new();
        content.extend_from_slice(b"--- Vestigium raw build log (opt-in, imported) ---\n");
        content.extend_from_slice(b"--- stdout ---\n");
        content.extend_from_slice(export.stdout.as_deref().unwrap_or("").as_bytes());
        content.extend_from_slice(b"\n--- stderr ---\n");
        content.extend_from_slice(export.stderr.as_deref().unwrap_or("").as_bytes());
        if !content.ends_with(b"\n") {
            content.push(b'\n');
        }
        atomic_write(path, &content)?;
        raw_logs.included = true;
        raw_logs.file_name = Some(basename(path));
    }

    let interrupted = tracer_blocked || tracer_truncated || export.complete == Some(false);
    // Incomplete imports exit 3 so automation cannot mistake them for complete
    // evidence; the exported build exit code remains recorded in child.exit_code.
    let exit_code = if interrupted {
        crate::error::EXIT_UNSUPPORTED
    } else {
        export.exit_code.unwrap_or(crate::error::EXIT_OK)
    };
    let success = !interrupted && export.exit_code == Some(0) && diagnostics.is_empty();
    let now = now_utc();
    let export_name = basename(&opts.export_path);
    let run_id = export.run_id.clone().unwrap_or_else(|| {
        format!(
            "run-import-{}",
            &sha256_hex(format!("{}:{}", export_name, export_sha).as_bytes())[..12]
        )
    });

    let record = RunRecord {
        schema_version: SCHEMA_RUN.to_string(),
        role: opts.role,
        run_id,
        started_at: export.timestamp.clone().unwrap_or_else(|| now.clone()),
        finished_at: export.timestamp.clone().unwrap_or(now),
        duration_ms: export.duration_ms.unwrap_or(0),
        repository,
        build_input_digest: export.build_input_digest.clone(),
        workflow,
        selected_step,
        command,
        environment,
        tools,
        executed_tools: executed_tools.into_iter().collect(),
        child: ChildResult {
            exit_code: export.exit_code,
            signal: None,
            success,
            cancelled: false,
            internal_failure: if interrupted {
                Some("Undertow export was blocked, truncated or incomplete.".into())
            } else {
                None
            },
        },
        declared_outputs: output_checks,
        diagnostics,
        capture: CaptureCompleteness {
            complete,
            stdout_truncated: false,
            stderr_truncated: false,
            gaps,
        },
        evidence_origin: origins,
        imported_from: Some(ImportInfo {
            format: "undertow-v1".into(),
            export_schema_version: export.schema_version.clone(),
            export_file_name: export_name,
            export_sha256: export_sha,
            authenticated: false,
            raw_paths_collected: false,
            note: "Imported from an Undertow v1 export; not independently authenticated. Raw paths were not collected.".into(),
        }),
        raw_logs,
        synthetic: env::var("VESTIGIUM_SYNTHETIC")
            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            .unwrap_or(false),
    };

    let bytes = json_bytes_pretty(&record)?;
    atomic_write(&opts.out_path, &bytes)?;
    Ok(ImportOutcome {
        record,
        exit_code,
        raw_log_path,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn external_digest_and_basenames_are_handled_safely() {
        assert!(safe_basename_token("ext:abc123").is_none());
        assert_eq!(
            safe_basename_token("/usr/bin/rsync").as_deref(),
            Some("rsync")
        );
        assert_eq!(safe_basename_token("rsync").as_deref(), Some("rsync"));
        assert!(safe_basename_token("bad/name with space").is_none());
        let _ = ImportOptions {
            role: Role::Source,
            export_path: PathBuf::new(),
            out_path: PathBuf::new(),
            raw_logs: false,
        };
        let _ = Path::new("/tmp/x");
    }
}
