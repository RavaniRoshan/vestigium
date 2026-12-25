//! Versioned data contracts and small validation helpers.
//!
//! All shareable records are JSON with an explicit schema version. The
//! functions here do not read the environment or run commands; rules and
//! verification consume these values as pure data.

use crate::error::{AppError, AppResult};
use crate::inventory::ToolCheck;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const SCHEMA_CONFIG: &str = "vestigium.config.v1";
pub const SCHEMA_RUN: &str = "vestigium.run.v1";
pub const SCHEMA_FINDINGS: &str = "vestigium.findings.v1";
pub const SCHEMA_MANIFEST: &str = "vestigium.manifest.v1";
pub const SCHEMA_UNDERTOW_EXPORT: &str = "undertow.export.v1";

pub const CONFIG_REL_PATH: &str = ".vestigium/config.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Source,
    Target,
    Repaired,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Role::Source => "source",
            Role::Target => "target",
            Role::Repaired => "repaired",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TrackedChanges {
    /// "clean", "dirty" or "unknown".
    pub status: String,
    pub changed_files: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RepositoryInfo {
    pub revision: Option<String>,
    pub tracked_changes: TrackedChanges,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WorkflowInfo {
    pub path: String,
    pub sha256: String,
    pub job_id: String,
    pub job_name: Option<String>,
    pub runner_label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SelectedStep {
    /// One-based step number in the supported job.
    pub index: usize,
    pub name: String,
    pub run: String,
    pub output_dirs: Vec<String>,
    pub output_excludes: Vec<String>,
    #[serde(default)]
    pub job_line_start: usize,
    #[serde(default)]
    pub job_line_end: usize,
    #[serde(default)]
    pub runner_line: usize,
    #[serde(default)]
    pub build_step_line: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CommandInfo {
    #[serde(default)]
    pub redacted_argv: Vec<String>,
    pub display: String,
    pub fingerprint: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct EnvironmentInfo {
    pub os_id: String,
    pub os_version_id: String,
    pub os_pretty_name: String,
    pub architecture: String,
    pub runner_kind: String,
    pub image_identifier: Option<String>,
    #[serde(default)]
    pub evidence_origin: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ChildResult {
    pub exit_code: Option<i32>,
    pub signal: Option<i32>,
    pub success: bool,
    pub cancelled: bool,
    pub internal_failure: Option<String>,
}

impl ChildResult {
    pub fn exit_code_or_signal_code(&self) -> i32 {
        if let Some(code) = self.exit_code {
            return code;
        }
        if let Some(sig) = self.signal {
            return 128 + sig;
        }
        1
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Diagnostic {
    pub code: String,
    pub tool: Option<String>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct OutputFile {
    pub path: String,
    pub sha256: String,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct OutputCheck {
    pub path: String,
    pub exists: bool,
    pub file_count: usize,
    pub digest: Option<String>,
    pub files: Vec<OutputFile>,
    #[serde(default)]
    pub excluded: Vec<String>,
}

impl OutputCheck {
    pub fn is_empty(&self) -> bool {
        !self.exists || self.file_count == 0
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CaptureCompleteness {
    pub complete: bool,
    pub stdout_truncated: bool,
    pub stderr_truncated: bool,
    #[serde(default)]
    pub gaps: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct RawLogInfo {
    pub included: bool,
    pub file_name: Option<String>,
    #[serde(default)]
    pub stdout_truncated: bool,
    #[serde(default)]
    pub stderr_truncated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ImportInfo {
    pub format: String,
    pub export_schema_version: String,
    pub export_file_name: String,
    pub export_sha256: String,
    pub authenticated: bool,
    pub raw_paths_collected: bool,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RunRecord {
    pub schema_version: String,
    pub role: Role,
    pub run_id: String,
    pub started_at: String,
    pub finished_at: String,
    pub duration_ms: u64,
    pub repository: RepositoryInfo,
    pub build_input_digest: Option<String>,
    pub workflow: Option<WorkflowInfo>,
    pub selected_step: Option<SelectedStep>,
    pub command: CommandInfo,
    pub environment: EnvironmentInfo,
    pub tools: Vec<ToolCheck>,
    #[serde(default)]
    pub executed_tools: Vec<String>,
    pub child: ChildResult,
    pub declared_outputs: Vec<OutputCheck>,
    pub diagnostics: Vec<Diagnostic>,
    pub capture: CaptureCompleteness,
    #[serde(default)]
    pub evidence_origin: BTreeMap<String, String>,
    pub imported_from: Option<ImportInfo>,
    pub raw_logs: RawLogInfo,
    #[serde(default)]
    pub synthetic: bool,
}

impl RunRecord {
    pub fn tool(&self, name: &str) -> Option<&ToolCheck> {
        self.tools.iter().find(|t| t.tool == name)
    }

    pub fn output(&self, path: &str) -> Option<&OutputCheck> {
        self.declared_outputs.iter().find(|o| o.path == path)
    }

    pub fn exit_code(&self) -> Option<i32> {
        self.child.exit_code
    }
}

pub fn validate_run(record: &RunRecord, label: &str) -> AppResult<()> {
    if record.schema_version != SCHEMA_RUN {
        return Err(AppError::unsupported(format!(
            "{label} uses unsupported schema version '{}'; expected '{SCHEMA_RUN}'.",
            record.schema_version
        )));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Findings and verification contracts
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ConfidenceState {
    Observed,
    Suspected,
    ConfirmedOnTarget,
    Unresolved,
    Unsupported,
}

impl ConfidenceState {
    pub fn as_str(self) -> &'static str {
        match self {
            ConfidenceState::Observed => "observed",
            ConfidenceState::Suspected => "suspected",
            ConfidenceState::ConfirmedOnTarget => "confirmed-on-target",
            ConfidenceState::Unresolved => "unresolved",
            ConfidenceState::Unsupported => "unsupported",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AffectedStep {
    pub workflow_path: String,
    pub job_id: String,
    pub step_index: usize,
    pub step_name: String,
    pub command: String,
    #[serde(default)]
    pub job_line_start: usize,
    #[serde(default)]
    pub job_line_end: usize,
    #[serde(default)]
    pub build_step_line: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CandidateDependency {
    pub tool: String,
    pub package: String,
    pub package_component: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProposedChange {
    /// e.g. "workflow-setup-step", "image-prerequisite", "operator-path-fix",
    /// "define-output-contract", "repair-interpreter".
    pub kind: String,
    pub description: String,
    #[serde(default)]
    pub packages: Vec<String>,
    #[serde(default)]
    pub tools: Vec<String>,
    pub patchable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Finding {
    pub rule_id: String,
    pub state: ConfidenceState,
    pub affected_step: AffectedStep,
    pub observed_fact: String,
    pub source_record_pointer: String,
    pub candidate_dependency: Option<CandidateDependency>,
    pub proposed_change: ProposedChange,
    pub reason: String,
    pub patchable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NonFinding {
    pub code: String,
    pub tool: Option<String>,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FileRef {
    pub file_name: String,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PatchRef {
    pub file_name: String,
    pub sha256: String,
    /// "workflow-setup-step" or "image-prerequisite".
    pub mode: String,
    pub source_runner_label: String,
    pub target_runner_label: String,
    pub tools: Vec<String>,
    pub packages: Vec<String>,
    #[serde(default)]
    pub package_source_notes: Vec<String>,
    #[serde(default)]
    pub empty: bool,
    #[serde(default)]
    pub source_workflow_sha256: Option<String>,
    #[serde(default)]
    pub patched_workflow_sha256: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CandidateFix {
    pub mode: String,
    pub target_runner_label: String,
    pub source_runner_label: String,
    pub tools: Vec<String>,
    pub packages: Vec<String>,
    #[serde(default)]
    pub package_source_notes: Vec<String>,
    pub patch: Option<PatchRef>,
    pub image_recipe: Option<FileRef>,
    pub manual_workflow: Option<FileRef>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct VerificationCheck {
    pub id: String,
    /// "pass" or "fail" (rendered with a text label, never color alone).
    pub status: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SetupDelta {
    pub tool: String,
    pub package: String,
    pub target_resolved: bool,
    pub repaired_resolved: bool,
    pub target_package_installed: Option<bool>,
    pub repaired_package_installed: Option<bool>,
    pub candidate_patch_sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct VerificationSummary {
    pub verified: bool,
    /// "build-command" or "hosted-runner".
    pub verification_level: String,
    pub actual_hosted_runner_badge: bool,
    /// "not-performed" or "manual-workflow-provided".
    pub workflow_verification: String,
    pub bundle_only: bool,
    pub checks: Vec<VerificationCheck>,
    pub setup_delta: Vec<SetupDelta>,
    #[serde(default)]
    pub unknowns: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FindingsFile {
    pub schema_version: String,
    pub migration_id: String,
    pub generated_at: String,
    pub verdict: String,
    pub findings: Vec<Finding>,
    #[serde(default)]
    pub non_findings: Vec<NonFinding>,
    pub candidate_fix: Option<CandidateFix>,
    pub verification: Option<VerificationSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RecordRef {
    pub file_name: String,
    pub role: Role,
    pub sha256: String,
    pub run_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct InputRefs {
    pub source: RecordRef,
    pub target: RecordRef,
    pub repaired: Option<RecordRef>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Records {
    pub source: RunRecord,
    pub target: RunRecord,
    pub repaired: Option<RunRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Manifest {
    pub schema_version: String,
    /// "migration" or "verification".
    pub kind: String,
    pub generated_at: String,
    pub migration_id: String,
    pub verdict: String,
    pub verification_level: Option<String>,
    pub actual_hosted_runner_badge: bool,
    pub workflow_verification: String,
    pub inputs: InputRefs,
    pub records: Records,
    pub findings_sha256: String,
    pub report_sha256: String,
    #[serde(default)]
    pub content_hashes: BTreeMap<String, String>,
    pub candidate_fix: Option<CandidateFix>,
    pub verification: Option<VerificationSummary>,
}

impl Manifest {
    pub fn validate_schema(&self, label: &str) -> AppResult<()> {
        if self.schema_version != SCHEMA_MANIFEST {
            return Err(AppError::unsupported(format!(
                "{label} uses unsupported schema version '{}'; expected '{SCHEMA_MANIFEST}'.",
                self.schema_version
            )));
        }
        Ok(())
    }
}

pub fn validate_findings_schema(findings: &FindingsFile, label: &str) -> AppResult<()> {
    if findings.schema_version != SCHEMA_FINDINGS {
        return Err(AppError::unsupported(format!(
            "{label} uses unsupported schema version '{}'; expected '{SCHEMA_FINDINGS}'.",
            findings.schema_version
        )));
    }
    Ok(())
}
