//! Capture of build commands.
//!
//! Only an operator-supplied argv is ever executed. Output is bounded, the
//! child runs in its own process group, and cancellation terminates the whole
//! group while retaining the real exit status.

pub mod undertow;

use crate::error::{AppError, AppResult};
use crate::evidence::{
    CaptureCompleteness, ChildResult, CommandInfo, Diagnostic, EnvironmentInfo, OutputCheck,
    OutputFile, RawLogInfo, RepositoryInfo, Role, RunRecord, SelectedStep, TrackedChanges,
    WorkflowInfo, SCHEMA_RUN,
};
use crate::inventory::{collect_tools, ToolCheck};
use crate::util::{
    atomic_write, command_fingerprint, display_command, glob_match, json_bytes_pretty, now_utc,
    redact_argv, sha256_hex, timestamp_compact,
};
use crate::workflow::{load_config, Config};
use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::io::Read;
use std::os::unix::process::CommandExt;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Once;
use std::thread;
use std::time::{Duration, Instant};

pub const MAX_CAPTURE_OUTPUT_BYTES: usize = 256 * 1024;

static CANCELLED: AtomicBool = AtomicBool::new(false);
static SIGNALS_ONCE: Once = Once::new();

extern "C" fn on_cancel_signal(_sig: i32) {
    CANCELLED.store(true, Ordering::SeqCst);
}

pub fn install_signal_handlers() {
    SIGNALS_ONCE.call_once(|| unsafe {
        libc::signal(
            libc::SIGINT,
            on_cancel_signal as *const () as libc::sighandler_t,
        );
        libc::signal(
            libc::SIGTERM,
            on_cancel_signal as *const () as libc::sighandler_t,
        );
    });
}

#[derive(Debug, Clone)]
pub struct CaptureOptions {
    pub role: Role,
    pub out_path: PathBuf,
    pub raw_logs: bool,
    pub command: Vec<String>,
    pub config_path: PathBuf,
}

#[derive(Debug)]
pub struct CaptureOutcome {
    pub record: RunRecord,
    pub exit_code: i32,
    pub raw_log_path: Option<PathBuf>,
}

#[derive(Debug)]
struct ChildOutput {
    exit_code: Option<i32>,
    signal: Option<i32>,
    cancelled: bool,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    stdout_truncated: bool,
    stderr_truncated: bool,
    spawn_error: Option<String>,
}

fn read_bounded<R: Read + Send + 'static>(
    mut reader: R,
    limit: usize,
) -> thread::JoinHandle<(Vec<u8>, bool)> {
    thread::spawn(move || {
        let mut kept: Vec<u8> = Vec::new();
        let mut truncated = false;
        let mut buf = [0u8; 8192];
        loop {
            match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    if kept.len() < limit {
                        let take = (limit - kept.len()).min(n);
                        kept.extend_from_slice(&buf[..take]);
                        if take < n {
                            truncated = true;
                        }
                    } else {
                        truncated = true;
                    }
                }
                Err(_) => break,
            }
        }
        (kept, truncated)
    })
}

fn kill_process_group(pid: u32, signal: i32) {
    // The child was placed in its own process group with pgid == pid.
    unsafe {
        libc::kill(-(pid as i32), signal);
    }
}

fn run_supervised(argv: &[String]) -> AppResult<ChildOutput> {
    if argv.is_empty() {
        return Err(AppError::usage(
            "capture requires a command after '--', for example: vestigium capture --role source --out old.json -- bash site/build.sh",
        ));
    }
    install_signal_handlers();

    let mut command = Command::new(&argv[0]);
    command
        .args(&argv[1..])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command.process_group(0);

    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Ok(ChildOutput {
                exit_code: Some(127),
                signal: None,
                cancelled: false,
                stdout: Vec::new(),
                stderr: Vec::new(),
                stdout_truncated: false,
                stderr_truncated: false,
                spawn_error: Some("could not start command: executable not found".into()),
            });
        }
        Err(err) if err.kind() == std::io::ErrorKind::PermissionDenied => {
            return Ok(ChildOutput {
                exit_code: Some(126),
                signal: None,
                cancelled: false,
                stdout: Vec::new(),
                stderr: Vec::new(),
                stdout_truncated: false,
                stderr_truncated: false,
                spawn_error: Some("could not start command: permission denied".into()),
            });
        }
        Err(err) => {
            return Err(AppError::internal(format!(
                "could not start build command: {err}"
            )))
        }
    };

    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let stdout_reader = stdout_pipe.map(|p| read_bounded(p, MAX_CAPTURE_OUTPUT_BYTES));
    let stderr_reader = stderr_pipe.map(|p| read_bounded(p, MAX_CAPTURE_OUTPUT_BYTES));

    let pid = child.id();
    let status;
    let mut sent_term = false;
    let mut sent_kill = false;
    let mut kill_deadline = Instant::now();

    loop {
        if CANCELLED.load(Ordering::SeqCst) {
            if !sent_term {
                kill_process_group(pid, libc::SIGTERM);
                sent_term = true;
                kill_deadline = Instant::now() + Duration::from_secs(2);
            } else if !sent_kill && Instant::now() >= kill_deadline {
                kill_process_group(pid, libc::SIGKILL);
                sent_kill = true;
            }
        }
        match child.try_wait() {
            Ok(Some(st)) => {
                status = st;
                break;
            }
            Ok(None) => thread::sleep(Duration::from_millis(20)),
            Err(err) => {
                return Err(AppError::internal(format!(
                    "failed while waiting for build command: {err}"
                )))
            }
        }
    }

    let (stdout, stdout_truncated) = stdout_reader
        .map(|h| h.join().unwrap_or_else(|_| (Vec::new(), false)))
        .unwrap_or_else(|| (Vec::new(), false));
    let (stderr, stderr_truncated) = stderr_reader
        .map(|h| h.join().unwrap_or_else(|_| (Vec::new(), false)))
        .unwrap_or_else(|| (Vec::new(), false));

    Ok(ChildOutput {
        exit_code: status.code(),
        signal: status.signal(),
        cancelled: sent_term || sent_kill,
        stdout,
        stderr,
        stdout_truncated,
        stderr_truncated,
        spawn_error: None,
    })
}

fn scan_diagnostics(
    stdout: &[u8],
    stderr: &[u8],
    exit_code: Option<i32>,
    cancelled: bool,
) -> Vec<Diagnostic> {
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(stdout),
        String::from_utf8_lossy(stderr)
    );
    let lower = combined.to_ascii_lowercase();
    let mut out: Vec<Diagnostic> = Vec::new();
    fn push_unique(out: &mut Vec<Diagnostic>, diag: Diagnostic) {
        if !out
            .iter()
            .any(|d| d.code == diag.code && d.tool == diag.tool)
        {
            out.push(diag);
        }
    }

    if cancelled {
        push_unique(
            &mut out,
            Diagnostic {
                code: "CANCELLED".into(),
                tool: None,
                message: "The build command was cancelled by the operator signal.".into(),
            },
        );
    }

    for tool in ["rsync", "jq", "python3", "pip3"] {
        let t = tool.to_ascii_lowercase();
        let patterns = [
            format!("{t}: command not found"),
            format!("{t}: not found"),
            format!("env: ‘{t}’"),
            format!("env: '{t}'"),
            format!("{t}: no such file or directory"),
        ];
        if patterns.iter().any(|p| lower.contains(p)) {
            push_unique(
                &mut out,
                Diagnostic {
                    code: "MISSING_EXECUTABLE".into(),
                    tool: Some(tool.into()),
                    message: format!("Build output reported that '{tool}' could not be found."),
                },
            );
        }
    }

    if lower.contains("bad interpreter")
        || lower.contains("cannot execute binary file")
        || lower.contains("exec format error")
    {
        push_unique(
            &mut out,
            Diagnostic {
                code: "INTERPRETER_INCOMPATIBLE".into(),
                tool: None,
                message: "Build output reported an interpreter or executable-format failure."
                    .into(),
            },
        );
    }

    if exit_code == Some(127) && !out.iter().any(|d| d.code == "MISSING_EXECUTABLE") {
        push_unique(
            &mut out,
            Diagnostic {
                code: "COMMAND_NOT_FOUND".into(),
                tool: None,
                message: "Build exited 127 (command not found); no allowlisted tool name was identified in the captured diagnostic output.".into(),
            },
        );
    }
    if exit_code == Some(126) {
        push_unique(
            &mut out,
            Diagnostic {
                code: "COMMAND_NOT_EXECUTABLE".into(),
                tool: None,
                message: "Build exited 126 (command found but not executable).".into(),
            },
        );
    }

    out
}

fn parse_os_release() -> (String, String, String) {
    let Ok(text) = fs::read_to_string("/etc/os-release") else {
        return ("unknown".into(), "unknown".into(), "unknown".into());
    };
    let mut id = "unknown".to_string();
    let mut version_id = "unknown".to_string();
    let mut pretty = "unknown".to_string();
    for line in text.lines() {
        let line = line.trim();
        if let Some(v) = line.strip_prefix("ID=") {
            id = v.trim().trim_matches('"').to_string();
        } else if let Some(v) = line.strip_prefix("VERSION_ID=") {
            version_id = v.trim().trim_matches('"').to_string();
        } else if let Some(v) = line.strip_prefix("PRETTY_NAME=") {
            pretty = v.trim().trim_matches('"').to_string();
        }
    }
    (id, version_id, pretty)
}

fn collect_environment() -> (EnvironmentInfo, Vec<String>) {
    let (os_id, os_version_id, os_pretty_name) = parse_os_release();
    let architecture = env::consts::ARCH.to_string();
    let raw_kind = env::var("VESTIGIUM_RUNNER_KIND").unwrap_or_default();
    let mut gaps = Vec::new();
    // An operator cannot earn the hosted-runner classification just by setting
    // VESTIGIUM_RUNNER_KIND: GitHub's own hosted-runner indicators (including
    // the runner image and run identity) must also be present. Imports and
    // synthetic captures are blocked again in verify.
    let hosted_image_os = env::var("ImageOS").ok().filter(|v| !v.trim().is_empty());
    let hosted_image_version = env::var("ImageVersion")
        .ok()
        .filter(|v| !v.trim().is_empty());
    let detected_hosted = env::var("GITHUB_ACTIONS").unwrap_or_default() == "true"
        && env::var("RUNNER_ENVIRONMENT").unwrap_or_default() == "github-hosted"
        && env::var("GITHUB_RUN_ID")
            .map(|v| !v.trim().is_empty())
            .unwrap_or(false)
        && hosted_image_os.is_some()
        && hosted_image_version.is_some();
    let runner_kind = match raw_kind.as_str() {
        "local" => "local".to_string(),
        "emulated" => "emulated".to_string(),
        "github-hosted" => {
            if detected_hosted {
                "github-hosted".to_string()
            } else {
                gaps.push(
                    "VESTIGIUM_RUNNER_KIND=github-hosted was ignored because GitHub hosted-runner indicators (GITHUB_ACTIONS=true, RUNNER_ENVIRONMENT=github-hosted) were not present; recorded as local."
                        .into(),
                );
                "local".to_string()
            }
        }
        "" => {
            if detected_hosted {
                "github-hosted".to_string()
            } else {
                "local".to_string()
            }
        }
        other => {
            gaps.push(format!(
                "VESTIGIUM_RUNNER_KIND='{other}' is not one of local|emulated|github-hosted; recorded as local."
            ));
            "local".to_string()
        }
    };
    let (image_identifier, image_origin) = if detected_hosted {
        (
            Some(format!(
                "{}-{}",
                hosted_image_os.as_deref().unwrap_or("unknown").trim(),
                hosted_image_version.as_deref().unwrap_or("unknown").trim()
            )),
            "env:ImageOS+ImageVersion",
        )
    } else {
        match env::var("VESTIGIUM_IMAGE_ID") {
            Ok(v) if !v.trim().is_empty() => (
                Some(crate::util::redact_token(v.trim())),
                "env:VESTIGIUM_IMAGE_ID",
            ),
            _ => (None, "unknown"),
        }
    };
    let mut origin = BTreeMap::new();
    origin.insert("os_release".into(), "file:/etc/os-release".into());
    origin.insert("architecture".into(), "rust:std::env::consts::ARCH".into());
    origin.insert(
        "runner_kind".into(),
        "env:VESTIGIUM_RUNNER_KIND+GitHub-indicators|default:local".into(),
    );
    origin.insert("image_identifier".into(), image_origin.into());
    (
        EnvironmentInfo {
            os_id,
            os_version_id,
            os_pretty_name,
            architecture,
            runner_kind,
            image_identifier,
            evidence_origin: origin,
        },
        gaps,
    )
}

fn git_stdout(args: &[&str]) -> Option<Vec<u8>> {
    let output = Command::new("git")
        .args(args)
        .stdin(Stdio::null())
        .output()
        .ok()?;
    if output.status.success() {
        Some(output.stdout)
    } else {
        None
    }
}

fn collect_repository() -> RepositoryInfo {
    let revision = git_stdout(&["rev-parse", "HEAD"]).and_then(|bytes| {
        let s = String::from_utf8_lossy(&bytes).trim().to_string();
        if s.is_empty() {
            None
        } else {
            Some(s)
        }
    });
    let tracked_changes = match git_stdout(&["status", "--porcelain", "--untracked-files=no"]) {
        Some(bytes) => {
            let text = String::from_utf8_lossy(&bytes);
            let mut files = Vec::new();
            for line in text.lines().take(100) {
                if line.len() >= 4 {
                    files.push(line[3..].trim().to_string());
                }
            }
            if files.is_empty() {
                TrackedChanges {
                    status: "clean".into(),
                    changed_files: Vec::new(),
                }
            } else {
                TrackedChanges {
                    status: "dirty".into(),
                    changed_files: files,
                }
            }
        }
        None => TrackedChanges {
            status: "unknown".into(),
            changed_files: Vec::new(),
        },
    };
    RepositoryInfo {
        revision,
        tracked_changes,
    }
}

fn relative_to_cwd(path: &Path) -> Option<String> {
    let cwd = env::current_dir().ok()?;
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        cwd.join(path)
    };
    let rel = absolute.strip_prefix(&cwd).ok()?;
    Some(rel.to_string_lossy().replace('\\', "/"))
}

fn should_skip_input_path(
    rel: &str,
    workflow_path: Option<&str>,
    output_dirs: &[String],
    extra_excludes: &[String],
) -> bool {
    let rel = rel.trim_start_matches("./");
    if rel.is_empty()
        || rel.starts_with(".git/")
        || rel == ".git"
        || rel.starts_with(".vestigium/")
        || rel == ".vestigium"
        || rel.starts_with("target/")
        || rel == "target"
    {
        return true;
    }
    if let Some(wf) = workflow_path {
        if rel == wf {
            return true;
        }
    }
    for dir in output_dirs {
        let d = dir.trim_end_matches('/');
        if rel == d || rel.starts_with(&format!("{d}/")) {
            return true;
        }
    }
    for extra in extra_excludes {
        if rel == extra || rel.starts_with(&format!("{extra}/")) {
            return true;
        }
    }
    false
}

fn walk_files(root: &Path, dir: &Path, out: &mut Vec<String>) -> std::io::Result<()> {
    let mut entries: Vec<_> = fs::read_dir(dir)?.filter_map(|e| e.ok()).collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let path = entry.path();
        let ft = entry.file_type()?;
        if ft.is_dir() {
            let name = entry.file_name();
            if name == ".git" || name == "target" || name == ".vestigium" {
                continue;
            }
            walk_files(root, &path, out)?;
        } else if ft.is_file() || ft.is_symlink() {
            if let Ok(rel) = path.strip_prefix(root) {
                out.push(rel.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    Ok(())
}

fn build_input_digest(
    config: Option<&Config>,
    out_path: &Path,
    raw_log_path: Option<&Path>,
) -> Option<String> {
    let workflow_path = config.map(|c| c.workflow_path.as_str());
    let output_dirs: Vec<String> = config.map(|c| c.output_dirs.clone()).unwrap_or_default();
    let mut extra_excludes: Vec<String> = Vec::new();
    if let Some(p) = relative_to_cwd(out_path) {
        extra_excludes.push(p);
    }
    if let Some(p) = raw_log_path.and_then(relative_to_cwd) {
        extra_excludes.push(p);
    }

    let mut paths: Vec<String> = Vec::new();
    let mut used_git = false;
    if let Some(bytes) = git_stdout(&[
        "ls-files",
        "-z",
        "--cached",
        "--others",
        "--exclude-standard",
    ]) {
        used_git = true;
        for raw in bytes.split(|b| *b == 0) {
            if raw.is_empty() {
                continue;
            }
            let rel = String::from_utf8_lossy(raw).replace('\\', "/");
            paths.push(rel);
        }
    }
    if !used_git {
        if let Ok(cwd) = env::current_dir() {
            let _ = walk_files(&cwd, &cwd, &mut paths);
        }
    }
    paths.sort();
    paths.dedup();

    // Hash path + content (or symlink target bytes, never exposed) in a stable order.
    let mut hasher = sha2::Sha256::new();
    use sha2::Digest;
    let mut count: usize = 0;
    for rel in paths {
        if should_skip_input_path(&rel, workflow_path, &output_dirs, &extra_excludes) {
            continue;
        }
        let path = Path::new(&rel);
        let meta = match fs::symlink_metadata(path) {
            Ok(m) => m,
            Err(_) => continue,
        };
        if meta.file_type().is_symlink() {
            if let Ok(target) = fs::read_link(path) {
                hasher.update(rel.as_bytes());
                hasher.update([0]);
                hasher.update(b"symlink:");
                hasher.update(target.to_string_lossy().as_bytes());
                hasher.update([0]);
                count += 1;
            }
        } else if meta.is_file() {
            if let Ok(bytes) = fs::read(path) {
                hasher.update(rel.as_bytes());
                hasher.update([0]);
                hasher.update(b"file:");
                hasher.update(&bytes);
                hasher.update([0]);
                count += 1;
            }
        }
    }
    if count == 0 {
        return None;
    }
    let digest: [u8; 32] = hasher.finalize().into();
    Some(
        digest
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>(),
    )
}

fn collect_output_files(
    root: &Path,
    dir: &Path,
    rel_prefix: &str,
    files: &mut Vec<(String, PathBuf)>,
) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = entries.filter_map(|e| e.ok()).collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let path = entry.path();
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        let rel = if rel_prefix.is_empty() {
            name
        } else {
            format!("{rel_prefix}/{name}")
        };
        if ft.is_dir() {
            collect_output_files(root, &path, &rel, files);
        } else if ft.is_file() {
            let _ = root;
            files.push((rel, path));
        }
    }
}

pub fn check_outputs(output_dirs: &[String], excludes: &[String]) -> Vec<OutputCheck> {
    let mut checks = Vec::new();
    for declared in output_dirs {
        let path = Path::new(declared);
        let mut check = OutputCheck {
            path: declared.clone(),
            exists: path.exists(),
            file_count: 0,
            digest: None,
            files: Vec::new(),
            excluded: Vec::new(),
        };
        if !check.exists {
            checks.push(check);
            continue;
        }
        let mut found: Vec<(String, PathBuf)> = Vec::new();
        if path.is_dir() {
            collect_output_files(path, path, "", &mut found);
        } else if path.is_file() {
            found.push((
                path.file_name()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "output".into()),
                path.to_path_buf(),
            ));
        }
        found.sort_by(|a, b| a.0.cmp(&b.0));

        let mut digest_input = Vec::new();
        for (rel, full) in found {
            if excludes.iter().any(|pattern| glob_match(pattern, &rel)) {
                check.excluded.push(rel);
                continue;
            }
            let Ok(bytes) = fs::read(&full) else {
                continue;
            };
            let hash = sha256_hex(&bytes);
            digest_input.extend_from_slice(rel.as_bytes());
            digest_input.push(0);
            digest_input.extend_from_slice(hash.as_bytes());
            digest_input.push(b'\n');
            check.files.push(OutputFile {
                path: rel,
                sha256: hash,
                size: bytes.len() as u64,
            });
        }
        check.file_count = check.files.len();
        check.digest = Some(sha256_hex(&digest_input));
        checks.push(check);
    }
    checks
}

pub fn raw_log_path_for(out_path: &Path) -> PathBuf {
    let mut s = out_path.as_os_str().to_os_string();
    s.push(".raw.log");
    PathBuf::from(s)
}

pub fn capture_command(opts: &CaptureOptions) -> AppResult<CaptureOutcome> {
    install_signal_handlers();
    let started_at = now_utc();
    let timer = Instant::now();

    let mut gaps: Vec<String> = Vec::new();
    let config = if opts.config_path.exists() {
        Some(load_config(&opts.config_path)?)
    } else {
        gaps.push(
            "No .vestigium/config.json was found; workflow identity, selected step and declared outputs are absent."
                .into(),
        );
        None
    };

    let (environment, env_gaps) = collect_environment();
    gaps.extend(env_gaps);
    let inventory = collect_tools();
    gaps.extend(inventory.gaps.clone());
    let repository = collect_repository();
    if repository.revision.is_none() {
        gaps.push(
            "Git revision is unavailable; repository identity and tracked-change status are unknown."
                .into(),
        );
    }
    if repository.tracked_changes.status == "dirty" {
        gaps.push(format!(
            "Tracked files were modified at capture time ({} file(s)); this record cannot certify a clean baseline.",
            repository.tracked_changes.changed_files.len()
        ));
    }

    let raw_log_path = if opts.raw_logs {
        Some(raw_log_path_for(&opts.out_path))
    } else {
        None
    };

    // Capture the input digest before the build runs so generated files outside
    // the declared outputs cannot silently become "inputs".
    let build_input_digest =
        build_input_digest(config.as_ref(), &opts.out_path, raw_log_path.as_deref());

    let child = run_supervised(&opts.command)?;
    let duration_ms = timer.elapsed().as_millis() as u64;
    let finished_at = now_utc();

    let mut diagnostics = scan_diagnostics(
        &child.stdout,
        &child.stderr,
        child.exit_code,
        child.cancelled,
    );
    if let Some(spawn_error) = &child.spawn_error {
        diagnostics.push(Diagnostic {
            code: "COMMAND_NOT_FOUND".into(),
            tool: Some(crate::util::basename(Path::new(&opts.command[0]))),
            message: spawn_error.clone(),
        });
    }

    let normalized = crate::util::normalized_argv(&opts.command);
    let redacted = redact_argv(&normalized);
    let fingerprint = Some(command_fingerprint(&opts.command));
    let command = CommandInfo {
        display: display_command(&redacted),
        redacted_argv: redacted,
        fingerprint,
    };

    let (workflow, selected_step, declared_outputs) = match &config {
        Some(cfg) => {
            let workflow = WorkflowInfo {
                path: cfg.workflow_path.clone(),
                sha256: cfg.workflow_sha256.clone(),
                job_id: cfg.job_id.clone(),
                job_name: cfg.job_name.clone(),
                runner_label: cfg.runner_label.clone(),
            };
            let selected = SelectedStep {
                index: cfg.step_index,
                name: cfg.step_name.clone(),
                run: cfg.step_run.clone(),
                output_dirs: cfg.output_dirs.clone(),
                output_excludes: cfg.output_excludes.clone(),
                job_line_start: cfg.job_line_start,
                job_line_end: cfg.job_line_end,
                runner_line: cfg.runner_line,
                build_step_line: cfg.build_step_line,
            };
            let outputs = check_outputs(&cfg.output_dirs, &cfg.output_excludes);
            (Some(workflow), Some(selected), outputs)
        }
        None => (None, None, Vec::new()),
    };

    let seed = format!(
        "{}:{}:{}:{}",
        started_at,
        std::process::id(),
        opts.role.as_str(),
        command.fingerprint.as_deref().unwrap_or("")
    );
    let run_id = format!(
        "run-{}-{}",
        timestamp_compact(),
        &sha256_hex(seed.as_bytes())[..12]
    );

    let mut origin: BTreeMap<String, String> = BTreeMap::new();
    origin.insert("role".into(), "operator-argument:--role".into());
    origin.insert(
        "command".into(),
        "operator-argv:captured-after-redaction".into(),
    );
    origin.insert(
        "command.fingerprint".into(),
        "sha256:normalized-argv(executable-basename)".into(),
    );
    origin.insert("repository".into(), "probe:git".into());
    origin.insert("build_input_digest".into(), "sha256:worktree-files".into());
    origin.insert("environment".into(), "probe:/etc/os-release+env".into());
    for (k, v) in &inventory.origins {
        origin.insert(k.clone(), v.clone());
    }
    origin.insert("outputs".into(), "probe:sha256-declared-outputs".into());
    origin.insert("child".into(), "process:exit-status".into());
    origin.insert("diagnostics".into(), "scanner:selected-codes-only".into());

    let mut completeness_gaps = gaps;
    if !opts.config_path.exists() {
        // already added above
    }
    if let Some(cfg) = &config {
        for out in &cfg.output_dirs {
            if !Path::new(out).exists() {
                completeness_gaps.push(format!(
                    "Declared output directory '{out}' did not exist after the build."
                ));
            }
        }
    }
    if child.stdout_truncated || child.stderr_truncated {
        completeness_gaps.push(format!(
            "Build output was truncated at the {MAX_CAPTURE_OUTPUT_BYTES}-byte capture bound."
        ));
    }

    let mut raw_logs = RawLogInfo::default();
    if let Some(path) = &raw_log_path {
        let mut content: Vec<u8> = Vec::new();
        content.extend_from_slice(b"--- Vestigium raw build log (opt-in) ---\n");
        content.extend_from_slice(format!("role: {}\n", opts.role.as_str()).as_bytes());
        content.extend_from_slice(format!("command: {}\n", command.display).as_bytes());
        content.extend_from_slice(b"--- stdout ---\n");
        content.extend_from_slice(&child.stdout);
        content.extend_from_slice(b"\n--- stderr ---\n");
        content.extend_from_slice(&child.stderr);
        if !content.ends_with(b"\n") {
            content.push(b'\n');
        }
        atomic_write(path, &content)?;
        raw_logs.included = true;
        raw_logs.file_name = Some(crate::util::basename(path));
        raw_logs.stdout_truncated = child.stdout_truncated;
        raw_logs.stderr_truncated = child.stderr_truncated;
    }

    let exit_code = child
        .exit_code
        .or_else(|| child.signal.map(|s| 128 + s))
        .unwrap_or(1);
    let success = child.exit_code == Some(0) && child.signal.is_none() && !child.cancelled;

    let record = RunRecord {
        schema_version: SCHEMA_RUN.to_string(),
        role: opts.role,
        run_id,
        started_at,
        finished_at,
        duration_ms,
        repository,
        build_input_digest,
        workflow,
        selected_step,
        command,
        environment,
        tools: inventory.tools.clone(),
        executed_tools: Vec::new(),
        child: ChildResult {
            exit_code: child.exit_code,
            signal: child.signal,
            success,
            cancelled: child.cancelled,
            internal_failure: child.spawn_error.clone(),
        },
        declared_outputs,
        diagnostics: diagnostics.clone(),
        capture: CaptureCompleteness {
            complete: true,
            stdout_truncated: child.stdout_truncated,
            stderr_truncated: child.stderr_truncated,
            gaps: completeness_gaps,
        },
        evidence_origin: origin,
        imported_from: None,
        raw_logs,
        synthetic: env::var("VESTIGIUM_SYNTHETIC")
            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            .unwrap_or(false),
    };

    let bytes = json_bytes_pretty(&record)?;
    atomic_write(&opts.out_path, &bytes)?;

    Ok(CaptureOutcome {
        record,
        exit_code,
        raw_log_path,
    })
}

pub fn find_tool<'a>(tools: &'a [ToolCheck], name: &str) -> Option<&'a ToolCheck> {
    tools.iter().find(|t| t.tool == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_checks_hash_files_and_report_exclusions() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("site");
        fs::create_dir_all(out.join("assets")).unwrap();
        fs::write(out.join("index.html"), "hello").unwrap();
        fs::write(out.join("assets/app.css"), "body{}").unwrap();
        fs::write(out.join("assets/app.css.map"), "map").unwrap();
        let checks = check_outputs(&[out.to_string_lossy().to_string()], &["*.map".into()]);
        assert_eq!(checks.len(), 1);
        assert_eq!(checks[0].file_count, 2);
        assert_eq!(checks[0].excluded, vec!["assets/app.css.map".to_string()]);
        assert!(checks[0].digest.is_some());
    }

    #[test]
    fn missing_output_is_visible() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("does-not-exist");
        let checks = check_outputs(&[missing.to_string_lossy().to_string()], &[]);
        assert!(!checks[0].exists);
    }

    #[test]
    fn diagnostics_use_fixed_codes_not_raw_log_text() {
        let stdout = b"";
        let stderr = b"site/build.sh: line 4: rsync: command not found\n<script>alert('x')</script> TOKEN=ghp_fake\n";
        let diags = scan_diagnostics(stdout, stderr, Some(127), false);
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].code, "MISSING_EXECUTABLE");
        assert_eq!(diags[0].tool.as_deref(), Some("rsync"));
        let json = serde_json::to_string(&diags).unwrap();
        assert!(!json.contains("script"));
        assert!(!json.contains("ghp_"));
    }

    #[test]
    fn raw_log_path_appends_suffix() {
        assert_eq!(
            raw_log_path_for(Path::new("old.json")),
            PathBuf::from("old.json.raw.log")
        );
    }
}
