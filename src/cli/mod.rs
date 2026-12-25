//! Command-line surface and exit-code mapping.

use crate::capture::undertow::{import_undertow, ImportOptions};
use crate::capture::{capture_command, CaptureOptions};
use crate::error::{AppError, AppResult, EXIT_OK};
use crate::evidence::{
    FindingsFile, Manifest, RecordRef, Records, Role, RunRecord, CONFIG_REL_PATH, SCHEMA_FINDINGS,
    SCHEMA_MANIFEST,
};
use crate::patch::{propose, ProposeOptions, FIX_MODE_IMAGE, FIX_MODE_WORKFLOW};
use crate::report::{render_report, write_report_dir};
use crate::rules::compare_records;
use crate::util::{basename, json_bytes_pretty, now_utc, sha256_hex};
use crate::verify::{verify, VerifyOptions};
use crate::workflow::{build_config, default_config_path, default_output_dirs, save_config};
use clap::{ArgAction, ColorChoice, Parser, Subcommand, ValueEnum};
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

#[derive(Parser, Debug)]
#[command(
    name = "vestigium",
    version,
    about = "Migrate one GitHub Actions Linux build job: capture, compare, propose, verify, report",
    color = ColorChoice::Never
)]
pub struct Cli {
    /// Emit machine-readable JSON to stdout (never colorized)
    #[arg(long, global = true)]
    pub json: bool,
    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Subcommand, Debug)]
pub enum Commands {
    /// Resolve a workflow build step and save .vestigium/config.json
    Init(InitArgs),
    /// Run an explicit build command (or import an Undertow v1 export) and write run.json
    Capture(CaptureArgs),
    /// Compare source and target run records and write a migration report directory
    Compare(CompareArgs),
    /// Propose a minimal workflow patch from a migration report directory
    Propose(ProposeArgs),
    /// Verify a repaired capture against a migration report and candidate patch
    Verify(VerifyArgs),
    /// Import an Undertow v1 export into a run.json record
    ImportUndertow(ImportUndertowArgs),
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum RoleArg {
    Source,
    Target,
    Repaired,
}

impl From<RoleArg> for Role {
    fn from(value: RoleArg) -> Self {
        match value {
            RoleArg::Source => Role::Source,
            RoleArg::Target => Role::Target,
            RoleArg::Repaired => Role::Repaired,
        }
    }
}

#[derive(clap::Args, Debug)]
pub struct InitArgs {
    #[arg(long)]
    pub workflow: String,
    #[arg(long)]
    pub job: String,
    #[arg(long)]
    pub step: usize,
    /// Declared build output directory (repeatable; default: site/dist)
    #[arg(long = "output-dir", action = ArgAction::Append)]
    pub output_dirs: Vec<String>,
    /// Relative path/glob to exclude from declared output checks (repeatable)
    #[arg(long = "output-exclude", action = ArgAction::Append)]
    pub output_excludes: Vec<String>,
}

#[derive(clap::Args, Debug)]
pub struct CaptureArgs {
    #[arg(long, value_enum)]
    pub role: RoleArg,
    #[arg(long)]
    pub out: PathBuf,
    /// Keep raw stdout/stderr in <out>.raw.log (local only, opt-in)
    #[arg(long)]
    pub raw_logs: bool,
    /// Import an Undertow v1 export instead of executing a command
    #[arg(long, value_name = "EXPORT_JSON")]
    pub from_undertow: Option<PathBuf>,
    /// Vestigium config path (default: .vestigium/config.json)
    #[arg(long)]
    pub config: Option<PathBuf>,
    /// Build argv after '--' (executed directly, never through a shell)
    #[arg(last = true, allow_hyphen_values = true)]
    pub command: Vec<String>,
}

#[derive(clap::Args, Debug)]
pub struct CompareArgs {
    pub source: PathBuf,
    pub target: PathBuf,
    #[arg(long)]
    pub out: PathBuf,
}

#[derive(clap::Args, Debug)]
pub struct ProposeArgs {
    pub migration_dir: PathBuf,
    #[arg(long)]
    pub target: String,
    #[arg(long)]
    pub out: PathBuf,
    /// Fix strategy: workflow (default) or image
    #[arg(long, default_value = "workflow")]
    pub fix: String,
}

#[derive(clap::Args, Debug)]
pub struct VerifyArgs {
    pub migration_dir: PathBuf,
    pub repaired: PathBuf,
    #[arg(long)]
    pub patch: PathBuf,
    #[arg(long)]
    pub out: PathBuf,
}

#[derive(clap::Args, Debug)]
pub struct ImportUndertowArgs {
    pub export: PathBuf,
    #[arg(long, value_enum)]
    pub role: RoleArg,
    #[arg(long)]
    pub out: PathBuf,
    #[arg(long)]
    pub raw_logs: bool,
}

pub fn run() -> i32 {
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(err) => {
            let _ = err.print();
            return err.exit_code();
        }
    };
    let json = cli.json;
    match dispatch(cli) {
        Ok(code) => code,
        Err(err) => {
            print_error(&err, json);
            err.code
        }
    }
}

fn print_error(err: &AppError, json: bool) {
    if json {
        let value = serde_json::json!({
            "error": err.message,
            "next": err.next,
            "exit_code": err.code,
        });
        eprintln!(
            "{}",
            serde_json::to_string(&value).unwrap_or_else(|_| "{}".into())
        );
    } else {
        eprintln!("error: {}", err.message);
        if let Some(next) = &err.next {
            eprintln!("next: {next}");
        }
    }
}

fn dispatch(cli: Cli) -> AppResult<i32> {
    match cli.command {
        Commands::Init(args) => cmd_init(args, cli.json),
        Commands::Capture(args) => cmd_capture(args, cli.json),
        Commands::Compare(args) => cmd_compare(args, cli.json),
        Commands::Propose(args) => cmd_propose(args, cli.json),
        Commands::Verify(args) => cmd_verify(args, cli.json),
        Commands::ImportUndertow(args) => cmd_import_undertow(args, cli.json),
    }
}

fn print_json<T: serde::Serialize>(value: &T) -> AppResult<()> {
    let text = serde_json::to_string_pretty(value)
        .map_err(|e| AppError::internal(format!("could not serialize JSON output: {e}")))?;
    println!("{text}");
    Ok(())
}

fn cmd_init(args: InitArgs, json: bool) -> AppResult<i32> {
    let outputs = if args.output_dirs.is_empty() {
        default_output_dirs()
    } else {
        args.output_dirs
    };
    let config = build_config(
        &args.workflow,
        &args.job,
        args.step,
        &outputs,
        &args.output_excludes,
    )?;

    let config_path = default_config_path();
    // Requirement: show the resolved name and command BEFORE saving config.
    // In JSON mode this progress goes to stderr so stdout stays valid JSON.
    let preview = |emit: &dyn Fn(&str)| {
        emit(&format!(
            "Resolved step {} (one-based): {}",
            config.step_index, config.step_name
        ));
        emit(&format!("Resolved command: {}", config.step_run));
        emit(&format!("Runner label: {}", config.runner_label));
        emit(&format!("Outputs: {}", config.output_dirs.join(", ")));
    };
    if json {
        preview(&|line| eprintln!("{line}"));
    } else {
        preview(&|line| println!("{line}"));
    }

    save_config(&config, config_path)?;

    if json {
        print_json(&serde_json::json!({
            "config_path": config_path,
            "schema_version": config.schema_version,
            "workflow_path": config.workflow_path,
            "workflow_sha256": config.workflow_sha256,
            "job_id": config.job_id,
            "job_name": config.job_name,
            "runner_label": config.runner_label,
            "step_index": config.step_index,
            "step_name": config.step_name,
            "step_run": config.step_run,
            "output_dirs": config.output_dirs,
            "output_excludes": config.output_excludes,
        }))?;
    } else {
        println!("Saved config: {}", config_path.display());
    }
    Ok(EXIT_OK)
}

fn cmd_capture(args: CaptureArgs, json: bool) -> AppResult<i32> {
    if args.from_undertow.is_some() && !args.command.is_empty() {
        return Err(AppError::usage(
            "use either --from-undertow <file> or a command after '--', not both.",
        ));
    }
    if args.from_undertow.is_none() && args.command.is_empty() {
        return Err(AppError::usage(
            "capture needs a command after '--', for example: vestigium capture --role source --out old.json -- bash site/build.sh",
        ));
    }
    let config_path = args
        .config
        .clone()
        .unwrap_or_else(|| PathBuf::from(CONFIG_REL_PATH));

    let (record, exit_code, raw_log) = if let Some(export) = args.from_undertow {
        let outcome = import_undertow(&ImportOptions {
            role: args.role.into(),
            export_path: export,
            out_path: args.out.clone(),
            raw_logs: args.raw_logs,
        })?;
        (outcome.record, outcome.exit_code, outcome.raw_log_path)
    } else {
        let outcome = capture_command(&CaptureOptions {
            role: args.role.into(),
            out_path: args.out.clone(),
            raw_logs: args.raw_logs,
            command: args.command,
            config_path,
        })?;
        (outcome.record, outcome.exit_code, outcome.raw_log_path)
    };

    if json {
        print_json(&record)?;
    } else {
        eprintln!(
            "Captured {} run {}: exit={}, duration={}ms, role={}",
            record.role.as_str(),
            record.run_id,
            exit_code,
            record.duration_ms,
            record.role.as_str()
        );
        if !record.diagnostics.is_empty() {
            let codes = record
                .diagnostics
                .iter()
                .map(|d| match &d.tool {
                    Some(t) => format!("{}:{}", d.code, t),
                    None => d.code.clone(),
                })
                .collect::<Vec<_>>()
                .join(", ");
            eprintln!("Selected diagnostics: {codes}");
        }
        if let Some(path) = &raw_log {
            eprintln!("Raw log written (local, opt-in): {}", path.display());
        }
        println!("Wrote run record: {}", args.out.display());
        println!("Run ID: {}", record.run_id);
        println!("Build exit code: {exit_code}");
    }
    Ok(exit_code)
}

fn load_run(path: &std::path::Path, label: &str) -> AppResult<(RunRecord, Vec<u8>)> {
    let bytes = fs::read(path).map_err(|e| {
        AppError::unsupported(format!(
            "cannot read {label} record '{}': {e}",
            path.display()
        ))
        .with_next("provide a run.json produced by vestigium capture")
    })?;
    let record: RunRecord = serde_json::from_slice(&bytes).map_err(|e| {
        AppError::unsupported(format!(
            "cannot parse {label} record '{}': {e}",
            path.display()
        ))
        .with_next("provide a run.json produced by vestigium capture")
    })?;
    crate::evidence::validate_run(&record, label)?;
    Ok((record, bytes))
}

fn cmd_compare(args: CompareArgs, json: bool) -> AppResult<i32> {
    let (source, source_bytes) = load_run(&args.source, "source")?;
    let (target, target_bytes) = load_run(&args.target, "target")?;
    let source_name = basename(&args.source);
    let target_name = basename(&args.target);
    let result = compare_records(&source, &target, &source_name, &target_name);
    let now = now_utc();
    let seed = format!(
        "{}:{}:{}",
        sha256_hex(&source_bytes),
        sha256_hex(&target_bytes),
        source.run_id
    );
    let migration_id = format!("mig-{}", &sha256_hex(seed.as_bytes())[..12]);

    let findings = FindingsFile {
        schema_version: SCHEMA_FINDINGS.into(),
        migration_id: migration_id.clone(),
        generated_at: now.clone(),
        verdict: result.verdict.clone(),
        findings: result.findings.clone(),
        non_findings: result.non_findings.clone(),
        candidate_fix: None,
        verification: None,
    };
    let findings_bytes = json_bytes_pretty(&findings)?;
    let findings_sha = sha256_hex(&findings_bytes);

    let mut manifest = Manifest {
        schema_version: SCHEMA_MANIFEST.into(),
        kind: "migration".into(),
        generated_at: now,
        migration_id,
        verdict: result.verdict.clone(),
        verification_level: None,
        actual_hosted_runner_badge: false,
        workflow_verification: "not-performed".into(),
        inputs: crate::evidence::InputRefs {
            source: RecordRef {
                file_name: source_name.clone(),
                role: Role::Source,
                sha256: sha256_hex(&source_bytes),
                run_id: source.run_id.clone(),
            },
            target: RecordRef {
                file_name: target_name.clone(),
                role: Role::Target,
                sha256: sha256_hex(&target_bytes),
                run_id: target.run_id.clone(),
            },
            repaired: None,
        },
        records: Records {
            source,
            target,
            repaired: None,
        },
        findings_sha256: findings_sha.clone(),
        report_sha256: String::new(),
        content_hashes: BTreeMap::new(),
        candidate_fix: None,
        verification: None,
    };
    let report_html = render_report(&manifest, &findings, None, None);
    let report_bytes = report_html.into_bytes();
    let report_sha = sha256_hex(&report_bytes);
    manifest.report_sha256 = report_sha.clone();
    manifest
        .content_hashes
        .insert("findings.json".into(), findings_sha);
    manifest
        .content_hashes
        .insert("report.html".into(), report_sha);
    let manifest_bytes = json_bytes_pretty(&manifest)?;

    let mut files: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    files.insert("findings.json".into(), findings_bytes);
    files.insert("report.html".into(), report_bytes);
    files.insert("manifest.json".into(), manifest_bytes);
    write_report_dir(&args.out, &files)?;

    if json {
        print_json(&serde_json::json!({
            "report_dir": args.out,
            "verdict": result.verdict,
            "exit_code": result.exit_code,
            "findings": result.findings,
            "non_findings": result.non_findings,
            "manifest": args.out.join("manifest.json"),
            "report": args.out.join("report.html"),
        }))?;
    } else {
        println!("Comparison verdict: {}", result.verdict);
        println!("Findings: {}", result.findings.len());
        println!("Non-findings: {}", result.non_findings.len());
        for f in &result.findings {
            println!(
                "  - {} [{}]: {}",
                f.rule_id,
                f.state.as_str(),
                f.observed_fact
            );
        }
        println!("Report: {}", args.out.join("report.html").display());
        println!("Manifest: {}", args.out.join("manifest.json").display());
    }
    if let Some(err) = &result.error {
        eprintln!("error: {err}");
        eprintln!("next: resolve the finding or recapture with complete evidence");
    }
    Ok(result.exit_code)
}

fn cmd_propose(args: ProposeArgs, json: bool) -> AppResult<i32> {
    let fix_mode = match args.fix.as_str() {
        "workflow" | "workflow-setup-step" | "setup-step" => FIX_MODE_WORKFLOW,
        "image" | "image-prerequisite" | "managed-image" => FIX_MODE_IMAGE,
        other => {
            return Err(AppError::usage(format!(
                "unknown --fix value '{other}'; use 'workflow' (default) or 'image'."
            )))
        }
    };
    let outcome = propose(&ProposeOptions {
        migration_dir: args.migration_dir.clone(),
        target: args.target.clone(),
        out: args.out.clone(),
        fix_mode: fix_mode.to_string(),
    })?;
    if json {
        print_json(&serde_json::json!({
            "patch": outcome.patch_path,
            "sha256": outcome.sha256,
            "empty": outcome.empty,
            "mode": outcome.mode,
            "manual_workflow": outcome.manual_workflow,
            "image_recipe": outcome.image_recipe,
            "report": args.migration_dir.join("report.html"),
        }))?;
    } else if outcome.empty {
        println!("Proposal is empty: the workflow already has the target runner label and required setup.");
        println!("Patch written (0 bytes): {}", outcome.patch_path.display());
    } else {
        println!("Candidate patch: {}", outcome.patch_path.display());
        println!("Patch sha256: {}", outcome.sha256);
        println!("Fix mode: {}", outcome.mode);
        if let Some(m) = &outcome.manual_workflow {
            println!("Manual verification workflow: {}", m.display());
        }
        if let Some(r) = &outcome.image_recipe {
            println!("Image recipe fragment: {}", r.display());
        }
        println!(
            "Updated report: {}",
            args.migration_dir.join("report.html").display()
        );
    }
    Ok(EXIT_OK)
}

fn cmd_verify(args: VerifyArgs, json: bool) -> AppResult<i32> {
    let outcome = verify(&VerifyOptions {
        migration_dir: args.migration_dir.clone(),
        repaired_path: args.repaired.clone(),
        patch_path: args.patch.clone(),
        out_dir: args.out.clone(),
    })?;
    if json {
        print_json(&serde_json::json!({
            "verified": outcome.verified,
            "verification_level": outcome.verification_level,
            "actual_hosted_runner_badge": outcome.actual_hosted_runner_badge,
            "checks": outcome.checks,
            "report_dir": outcome.out_dir,
            "report": outcome.out_dir.join("report.html"),
        }))?;
    } else {
        println!(
            "Verification: {}",
            if outcome.verified { "PASS" } else { "FAIL" }
        );
        println!("Verification level: {}", outcome.verification_level);
        println!(
            "Hosted-runner badge: {}",
            if outcome.actual_hosted_runner_badge {
                "YES"
            } else {
                "NO (build-command evidence only)"
            }
        );
        for c in &outcome.checks {
            println!("[{}] {}: {}", c.status.to_ascii_uppercase(), c.id, c.detail);
        }
        println!("Report: {}", outcome.out_dir.join("report.html").display());
    }
    Ok(if outcome.verified {
        EXIT_OK
    } else {
        crate::error::EXIT_VERIFY_FAILED
    })
}

fn cmd_import_undertow(args: ImportUndertowArgs, json: bool) -> AppResult<i32> {
    let outcome = import_undertow(&ImportOptions {
        role: args.role.into(),
        export_path: args.export,
        out_path: args.out.clone(),
        raw_logs: args.raw_logs,
    })?;
    if json {
        print_json(&outcome.record)?;
    } else {
        println!("Wrote imported run record: {}", args.out.display());
        println!("Run ID: {}", outcome.record.run_id);
        println!(
            "Imported evidence: not independently authenticated (exit code {})",
            outcome.exit_code
        );
    }
    Ok(outcome.exit_code)
}
