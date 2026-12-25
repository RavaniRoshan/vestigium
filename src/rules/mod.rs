//! Pure comparison rules over versioned run records.
//!
//! Rules never read the environment, run commands, or look at raw logs. Every
//! conclusion is derived from fields in `RunRecord` so it can be tested with
//! fixtures and reproduced later.

use crate::error::{EXIT_OK, EXIT_UNSUPPORTED};
use crate::evidence::{
    AffectedStep, CandidateDependency, ConfidenceState, Finding, NonFinding, Role, RunRecord,
};
use crate::inventory::{spec_for_tool, ToolCheck};

pub const RULE_MISSING_EXECUTABLE: &str = "RM-MISSING-EXECUTABLE";
pub const RULE_PATH_MISMATCH: &str = "RM-PATH-MISMATCH";
pub const RULE_INTERPRETER_MISMATCH: &str = "RM-INTERPRETER-MISMATCH";
pub const RULE_OUTPUT_MISMATCH: &str = "RM-OUTPUT-MISMATCH";
pub const RULE_EMPTY_OUTPUT: &str = "RM-EMPTY-OUTPUT";
pub const RULE_BASELINE_MISMATCH: &str = "RM-BASELINE-MISMATCH";
pub const RULE_DIRTY_REVISION: &str = "RM-DIRTY-REVISION";
pub const RULE_UNKNOWN_TARGET_FAILURE: &str = "RM-UNKNOWN-TARGET-FAILURE";
pub const RULE_INCOMPLETE_EVIDENCE: &str = "RM-INCOMPLETE-EVIDENCE";
pub const RULE_CONTEXT_MISMATCH: &str = "RM-CONTEXT-MISMATCH";
pub const RULE_UNSUPPORTED_DEPENDENCY: &str = "RM-UNSUPPORTED-DEPENDENCY";

#[derive(Debug, Clone)]
pub struct CompareResult {
    pub findings: Vec<Finding>,
    pub non_findings: Vec<NonFinding>,
    pub verdict: String,
    pub exit_code: i32,
    pub error: Option<String>,
}

fn affected_step(record: &RunRecord) -> AffectedStep {
    let workflow_path = record
        .workflow
        .as_ref()
        .map(|w| w.path.clone())
        .unwrap_or_else(|| "unknown".into());
    let job_id = record
        .workflow
        .as_ref()
        .map(|w| w.job_id.clone())
        .unwrap_or_else(|| "unknown".into());
    let (step_index, step_name, job_line_start, job_line_end, build_step_line) = record
        .selected_step
        .as_ref()
        .map(|s| {
            (
                s.index,
                s.name.clone(),
                s.job_line_start,
                s.job_line_end,
                s.build_step_line,
            )
        })
        .unwrap_or((0, "unknown".into(), 0, 0, 0));
    AffectedStep {
        workflow_path,
        job_id,
        step_index,
        step_name,
        command: record.command.display.clone(),
        job_line_start,
        job_line_end,
        build_step_line,
    }
}

fn package_phrase(tool: &ToolCheck) -> String {
    let pkg = &tool.package;
    match tool.package_installed {
        Some(true) => match &tool.package_version {
            Some(v) => format!("package '{pkg}' is installed (version {v}) on the captured target OS"),
            None => format!("package '{pkg}' is installed on the captured target OS"),
        },
        Some(false) => format!("package '{pkg}' is not installed on the captured target OS"),
        None => format!(
            "package '{pkg}' ownership is unknown (dpkg-query was unavailable or could not identify it)"
        ),
    }
}

fn refusal(
    rule_id: &str,
    state: ConfidenceState,
    record: &RunRecord,
    source_name: &str,
    fact: String,
    reason: String,
) -> CompareResult {
    let error_text = format!("{fact} {reason}");
    let finding = Finding {
        rule_id: rule_id.into(),
        state,
        affected_step: affected_step(record),
        observed_fact: fact,
        source_record_pointer: format!("{source_name}:run"),
        candidate_dependency: None,
        proposed_change: crate::evidence::ProposedChange {
            kind: "stop-and-review".into(),
            description: "Do not certify or auto-patch; resolve the stated evidence problem first."
                .into(),
            packages: Vec::new(),
            tools: Vec::new(),
            patchable: false,
        },
        reason,
        patchable: false,
    };
    CompareResult {
        findings: vec![finding],
        non_findings: Vec::new(),
        verdict: "refused".into(),
        exit_code: EXIT_UNSUPPORTED,
        error: Some(error_text),
    }
}

fn outputs_equal(source: &RunRecord, target: &RunRecord) -> Vec<String> {
    let mut differences = Vec::new();
    for src in &source.declared_outputs {
        let Some(tgt) = target.output(&src.path) else {
            differences.push(format!(
                "declared output '{}' is missing from the target record",
                src.path
            ));
            continue;
        };
        if src.is_empty() {
            differences.push(format!("source declared output '{}' is empty", src.path));
        }
        if !tgt.exists {
            differences.push(format!(
                "declared output '{}' does not exist on target",
                src.path
            ));
            continue;
        }
        for file in &src.files {
            match tgt.files.iter().find(|f| f.path == file.path) {
                Some(tfile) if tfile.sha256 == file.sha256 => {}
                Some(_) => differences.push(format!(
                    "{}: sha256 differs between source and target",
                    join_output(&src.path, &file.path)
                )),
                None => differences.push(format!(
                    "{}: present in source, missing on target",
                    join_output(&src.path, &file.path)
                )),
            }
        }
        for tfile in &tgt.files {
            if !src.files.iter().any(|f| f.path == tfile.path) {
                differences.push(format!(
                    "{}: present on target, missing in source",
                    join_output(&src.path, &tfile.path)
                ));
            }
        }
    }
    for tgt in &target.declared_outputs {
        if !source.declared_outputs.iter().any(|s| s.path == tgt.path) {
            differences.push(format!(
                "declared output '{}' is only present in the target record",
                tgt.path
            ));
        }
    }
    differences
}

fn join_output(root: &str, rel: &str) -> String {
    if root.is_empty() {
        rel.to_string()
    } else {
        format!("{}/{}", root.trim_end_matches('/'), rel)
    }
}

/// Pure comparison of a source and target record. Names are basenames used only
/// in pointers; no filesystem access happens here.
pub fn compare_records(
    source: &RunRecord,
    target: &RunRecord,
    source_name: &str,
    target_name: &str,
) -> CompareResult {
    if source.role != Role::Source || target.role != Role::Target {
        return refusal(
            RULE_BASELINE_MISMATCH,
            ConfidenceState::Unresolved,
            source,
            source_name,
            format!(
                "Expected the first record to have role 'source' and the second 'target', but got '{}' and '{}'.",
                source.role.as_str(),
                target.role.as_str()
            ),
            "Mislabeled records are refused rather than compared.".into(),
        );
    }

    if !source.child.success || source.child.exit_code != Some(0) {
        return refusal(
            RULE_BASELINE_MISMATCH,
            ConfidenceState::Unresolved,
            source,
            source_name,
            format!(
                "Source run did not exit 0 (exit_code={:?}, signal={:?}, cancelled={}).",
                source.child.exit_code, source.child.signal, source.child.cancelled
            ),
            "A dependency comparison needs a passing source baseline.".into(),
        );
    }

    if target.child.cancelled {
        return refusal(
            RULE_INCOMPLETE_EVIDENCE,
            ConfidenceState::Unresolved,
            target,
            target_name,
            "Target run was cancelled before completing.".into(),
            "A cancelled build is not evidence of an incompatibility; rerun the target capture to completion.".into(),
        );
    }

    if source.repository.tracked_changes.status != "clean"
        || target.repository.tracked_changes.status != "clean"
    {
        return refusal(
            RULE_DIRTY_REVISION,
            ConfidenceState::Unresolved,
            source,
            source_name,
            format!(
                "Tracked changes status was source='{}' and target='{}'.",
                source.repository.tracked_changes.status, target.repository.tracked_changes.status
            ),
            "A dirty or unknown revision cannot certify a reproducible baseline; commit or stash changes and recapture.".into(),
        );
    }

    if let (Some(a), Some(b)) = (&source.repository.revision, &target.repository.revision) {
        if a != b {
            return refusal(
                RULE_BASELINE_MISMATCH,
                ConfidenceState::Unresolved,
                source,
                source_name,
                format!(
                    "Source revision {} differs from target revision {}.",
                    short_hash(a),
                    short_hash(b)
                ),
                "Both records must come from the same commit.".into(),
            );
        }
    } else {
        return refusal(
            RULE_INCOMPLETE_EVIDENCE,
            ConfidenceState::Unresolved,
            source,
            source_name,
            "Repository revision is unknown in the source or target record.".into(),
            "Recapture from a git checkout so the revision can be checked.".into(),
        );
    }

    match (&source.build_input_digest, &target.build_input_digest) {
        (Some(a), Some(b)) if a == b => {}
        (Some(_), Some(_)) => {
            return refusal(
                RULE_BASELINE_MISMATCH,
                ConfidenceState::Unresolved,
                source,
                source_name,
                "Source and target build input digests differ.".into(),
                "The build inputs changed between captures; rerun both captures on the same commit and inputs.".into(),
            )
        }
        _ => {
            return refusal(
                RULE_INCOMPLETE_EVIDENCE,
                ConfidenceState::Unresolved,
                source,
                source_name,
                "Build input digest is missing from the source or target record.".into(),
                "Recapture with a readable git checkout so the baseline digest can be computed.".into(),
            )
        }
    }

    match (&source.command.fingerprint, &target.command.fingerprint) {
        (Some(a), Some(b)) if a == b => {}
        (Some(_), Some(_)) => {
            return refusal(
                RULE_BASELINE_MISMATCH,
                ConfidenceState::Unresolved,
                source,
                source_name,
                "Source and target command fingerprints differ.".into(),
                "Both captures must invoke the same build command.".into(),
            )
        }
        _ => {
            return refusal(
                RULE_INCOMPLETE_EVIDENCE,
                ConfidenceState::Unresolved,
                source,
                source_name,
                "Command fingerprint is missing from the source or target record.".into(),
                "Capture an explicit command after '--'.".into(),
            )
        }
    }

    if let (Some(sw), Some(tw)) = (&source.workflow, &target.workflow) {
        if sw.path != tw.path
            || sw.job_id != tw.job_id
            || sw.runner_label != tw.runner_label
            || source.selected_step.as_ref().map(|s| &s.name)
                != target.selected_step.as_ref().map(|s| &s.name)
            || source.selected_step.as_ref().map(|s| &s.run)
                != target.selected_step.as_ref().map(|s| &s.run)
        {
            return refusal(
                RULE_BASELINE_MISMATCH,
                ConfidenceState::Unresolved,
                source,
                source_name,
                "The selected workflow, job, runner label or build step differs between source and target.".into(),
                "Capture both runs from the same workflow configuration before proposing a patch.".into(),
            );
        }
    } else {
        return refusal(
            RULE_INCOMPLETE_EVIDENCE,
            ConfidenceState::Unresolved,
            source,
            source_name,
            "Workflow identity or selected step is missing from the source or target record."
                .into(),
            "Run vestigium init in the repository before capturing both records.".into(),
        );
    }

    if source.declared_outputs.iter().any(|o| o.is_empty()) || source.declared_outputs.is_empty() {
        return refusal(
            RULE_EMPTY_OUTPUT,
            ConfidenceState::Unresolved,
            source,
            source_name,
            "Source run has no declared output files to compare.".into(),
            "Run vestigium init with --output-dir pointing at the built site and recapture.".into(),
        );
    }

    if !source.capture.complete {
        return refusal(
            RULE_INCOMPLETE_EVIDENCE,
            ConfidenceState::Unresolved,
            source,
            source_name,
            format!(
                "Source capture is incomplete: {}",
                if source.capture.gaps.is_empty() {
                    "the capture marked itself incomplete".to_string()
                } else {
                    source.capture.gaps.join(" ")
                }
            ),
            "Rerun source capture with complete evidence or import a complete Undertow export."
                .into(),
        );
    }
    if !target.capture.complete {
        return refusal(
            RULE_INCOMPLETE_EVIDENCE,
            ConfidenceState::Unresolved,
            target,
            target_name,
            format!(
                "Target capture is incomplete: {}",
                if target.capture.gaps.is_empty() {
                    "the capture marked itself incomplete".to_string()
                } else {
                    target.capture.gaps.join(" ")
                }
            ),
            "Rerun target capture with complete evidence or import a complete Undertow export."
                .into(),
        );
    }
    if target.child.internal_failure.is_some() && target.child.exit_code.is_none() {
        return refusal(
            RULE_INCOMPLETE_EVIDENCE,
            ConfidenceState::Unresolved,
            target,
            target_name,
            "Target capture recorded an internal failure without a build exit code.".into(),
            "Rerun the capture and inspect the error on stderr.".into(),
        );
    }

    let mut findings: Vec<Finding> = Vec::new();
    let mut non_findings: Vec<NonFinding> = Vec::new();
    let target_exit = target.child.exit_code_or_signal_code();

    // A build that exits zero can still be incompatible if it produced a
    // different site. Compare checksums exactly; named exclusions are already
    // reflected in the captured OutputCheck.excluded list.
    if target.child.success && target.child.exit_code == Some(0) {
        for tool in &target.tools {
            if !tool.resolved {
                non_findings.push(NonFinding {
                    code: "TOOL_PROBED_NOT_USED".into(),
                    tool: Some(tool.tool.clone()),
                    note: format!(
                        "Target could not resolve '{}', but the target build exited 0, so no dependency on it is confirmed.",
                        tool.tool
                    ),
                });
            }
        }
        let differences = outputs_equal(source, target);
        if differences.is_empty() {
            return CompareResult {
                findings,
                non_findings,
                verdict: "no-incompatibility-observed".into(),
                exit_code: EXIT_OK,
                error: None,
            };
        }
        let shown = differences
            .iter()
            .take(8)
            .cloned()
            .collect::<Vec<_>>()
            .join("; ");
        findings.push(Finding {
            rule_id: RULE_OUTPUT_MISMATCH.into(),
            state: ConfidenceState::Observed,
            affected_step: affected_step(source),
            observed_fact: format!(
                "Both source and target exited 0, but declared outputs differ: {shown}."
            ),
            source_record_pointer: format!("{source_name}:declared_outputs; {target_name}:declared_outputs"),
            candidate_dependency: None,
            proposed_change: crate::evidence::ProposedChange {
                kind: "define-output-contract".into(),
                description: "Decide whether byte equality is required or define an explicit output manifest with named normalized/excluded fields; no automatic patch is generated.".into(),
                packages: Vec::new(),
                tools: Vec::new(),
                patchable: false,
            },
            reason: "A zero exit code is not equivalent build output. Exact checksums are the default; a timestamp or similar volatile field needs a narrower contract and named exclusions, which must be shown in the report.".into(),
            patchable: false,
        });
        return CompareResult {
            findings,
            non_findings,
            verdict: "needs-operator-action".into(),
            exit_code: EXIT_OK,
            error: None,
        };
    }

    // Target failed. Only diagnostic codes naming an allowlisted tool can
    // produce a dependency finding. Raw stderr is never consulted here.
    let mut failing_tools: Vec<(String, String)> = Vec::new();
    for diag in &target.diagnostics {
        let Some(tool) = &diag.tool else { continue };
        let relevant = diag.code == "MISSING_EXECUTABLE" || diag.code == "EXEC_FAILED";
        if relevant && !failing_tools.iter().any(|(t, _)| t == tool) {
            failing_tools.push((tool.clone(), diag.code.clone()));
        }
    }

    if failing_tools.is_empty() {
        let interpreter_broken = target.tools.iter().any(|t| {
            t.diagnostic_codes
                .iter()
                .any(|c| c == "INTERPRETER_INCOMPATIBLE")
        });
        if target
            .diagnostics
            .iter()
            .any(|d| d.code == "INTERPRETER_INCOMPATIBLE")
            || interpreter_broken
        {
            findings.push(Finding {
                rule_id: RULE_INTERPRETER_MISMATCH.into(),
                state: ConfidenceState::Observed,
                affected_step: affected_step(target),
                observed_fact: format!(
                    "Target run exited {target_exit} with diagnostic INTERPRETER_INCOMPATIBLE."
                ),
                source_record_pointer: format!("{target_name}:diagnostics[code=INTERPRETER_INCOMPATIBLE]"),
                candidate_dependency: None,
                proposed_change: crate::evidence::ProposedChange {
                    kind: "repair-interpreter".into(),
                    description: "Compare the interpreter and module resolution for python3 and pip3 on the target; a missing pip launcher alone is not enough to prescribe a system Python change.".into(),
                    packages: Vec::new(),
                    tools: vec!["python3".into(), "pip3".into()],
                    patchable: false,
                },
                reason: "Interpreter/launcher failures need a portable probe of the interpreter and the module before changing packages.".into(),
                patchable: false,
            });
            return CompareResult {
                findings,
                non_findings,
                verdict: "needs-operator-action".into(),
                exit_code: EXIT_OK,
                error: None,
            };
        }
        return refusal(
            RULE_UNKNOWN_TARGET_FAILURE,
            ConfidenceState::Unresolved,
            target,
            target_name,
            format!(
                "Target run exited {target_exit}, but the selected diagnostic codes did not identify an allowlisted missing tool or incompatibility."
            ),
            "Recapture with --raw-logs locally to inspect the build, or use an Undertow export that records exec events.".into(),
        );
    }

    let mut unresolved = false;
    for (tool_name, diag_code) in &failing_tools {
        let source_tool = source.tool(tool_name);
        let target_tool = target.tool(tool_name);
        let source_resolved = source_tool.map(|t| t.resolved).unwrap_or(false);
        let target_resolved = target_tool.map(|t| t.resolved).unwrap_or(false);

        if !source_resolved {
            return refusal(
                RULE_BASELINE_MISMATCH,
                ConfidenceState::Unresolved,
                source,
                source_name,
                format!(
                    "Tool '{tool_name}' was not resolvable in the source record either, so it is not a target-specific dependency."
                ),
                "Capture the source on a runner where the build passes with the same PATH contract as the build.".into(),
            );
        }

        if target_resolved {
            findings.push(Finding {
                rule_id: RULE_CONTEXT_MISMATCH.into(),
                state: ConfidenceState::Unresolved,
                affected_step: affected_step(target),
                observed_fact: format!(
                    "Target build output reported diagnostic {diag_code} for '{tool_name}', but the capture's PATH resolved '{tool_name}'. The build likely changes PATH or runs under a different environment."
                ),
                source_record_pointer: format!("{target_name}:tools[tool={tool_name}]"),
                candidate_dependency: Some(CandidateDependency {
                    tool: tool_name.clone(),
                    package: spec_for_tool(tool_name).map(|s| s.package.to_string()).unwrap_or_default(),
                    package_component: spec_for_tool(tool_name).map(|s| s.component.to_string()),
                }),
                proposed_change: crate::evidence::ProposedChange {
                    kind: "recapture-in-build-context".into(),
                    description: "Recapture in the same PATH/environment the build script uses (or import an Undertow executable trace) before changing the workflow.".into(),
                    packages: Vec::new(),
                    tools: vec![tool_name.clone()],
                    patchable: false,
                },
                reason: "The captured process environment and the failing build environment disagree; installing a package would be an unverified guess.".into(),
                patchable: false,
            });
            unresolved = true;
            continue;
        }

        let Some(target_check) = target_tool else {
            findings.push(Finding {
                rule_id: RULE_INCOMPLETE_EVIDENCE.into(),
                state: ConfidenceState::Unresolved,
                affected_step: affected_step(target),
                observed_fact: format!(
                    "Target build output reported {diag_code} for '{tool_name}', but no executable inventory entry exists for it."
                ),
                source_record_pointer: format!("{target_name}:diagnostics"),
                candidate_dependency: spec_for_tool(tool_name).map(|s| CandidateDependency {
                    tool: s.tool.into(),
                    package: s.package.into(),
                    package_component: Some(s.component.into()),
                }),
                proposed_change: crate::evidence::ProposedChange {
                    kind: "recapture-or-import".into(),
                    description: "Recapture the target on a Debian-family runner or import an Undertow v1 export with exec events.".into(),
                    packages: Vec::new(),
                    tools: vec![tool_name.clone()],
                    patchable: false,
                },
                reason: "The tool inventory is incomplete, so the dependency cannot be classified safely.".into(),
                patchable: false,
            });
            unresolved = true;
            continue;
        };

        let Some(spec) = spec_for_tool(tool_name) else {
            findings.push(Finding {
                rule_id: RULE_UNSUPPORTED_DEPENDENCY.into(),
                state: ConfidenceState::Unsupported,
                affected_step: affected_step(target),
                observed_fact: format!(
                    "Target build failed with {diag_code} for '{tool_name}', which is not in the audited tool/package allowlist."
                ),
                source_record_pointer: format!("{target_name}:tools[tool={tool_name}]"),
                candidate_dependency: None,
                proposed_change: crate::evidence::ProposedChange {
                    kind: "operator-review".into(),
                    description: "Review the dependency manually; automatic patching is limited to the closed allowlist (rsync, jq, python3/pip3).".into(),
                    packages: Vec::new(),
                    tools: vec![tool_name.clone()],
                    patchable: false,
                },
                reason: "Vestigium will not generate package installs for arbitrary tool names.".into(),
                patchable: false,
            });
            unresolved = true;
            continue;
        };

        // A missing pip launcher is not enough to prescribe a system Python
        // change when the mapped interpreter can already run `-m pip`.
        if spec.tool == "pip3" {
            if let Some(py) = target.tool("python3") {
                if py.module_pip_available == Some(true) {
                    findings.push(Finding {
                        rule_id: RULE_INTERPRETER_MISMATCH.into(),
                        state: ConfidenceState::Observed,
                        affected_step: affected_step(target),
                        observed_fact: format!(
                            "Target resolved python3 and `python3 -m pip` works (pip version {}), while the pip3 launcher failed to resolve ({}). A missing pip launcher alone is not evidence that the system Python needs changing.",
                            py.module_pip_version.as_deref().unwrap_or("unknown"),
                            diag_code
                        ),
                        source_record_pointer: format!(
                            "{source_name}:tools[tool=pip3]; {target_name}:tools[tool=pip3],tools[tool=python3]"
                        ),
                        candidate_dependency: Some(CandidateDependency {
                            tool: spec.tool.into(),
                            package: spec.package.into(),
                            package_component: Some(spec.component.into()),
                        }),
                        proposed_change: crate::evidence::ProposedChange {
                            kind: "repair-interpreter-launcher".into(),
                            description: "Prefer `python3 -m pip` or repair the pip3 launcher. Do not change the system Python or install a package solely because the pip3 launcher is missing while the module resolves.".into(),
                            packages: Vec::new(),
                            tools: vec!["pip3".into(), "python3".into()],
                            patchable: false,
                        },
                        reason: "The interpreter and module resolution were compared: the pip module is available through python3 even though the launcher is not.".into(),
                        patchable: false,
                    });
                    continue;
                }
            }
        }

        if target_check.path_mismatch || target_check.package_installed == Some(true) {
            let off_path = if target_check.binary_off_path {
                " A package-owned executable was found at a location outside the captured PATH."
            } else {
                " The package system reports the package installed even though the executable did not resolve."
            };
            findings.push(Finding {
                rule_id: RULE_PATH_MISMATCH.into(),
                state: ConfidenceState::Observed,
                affected_step: affected_step(target),
                observed_fact: format!(
                    "Target run exited {target_exit} and emitted {diag_code} for '{}'. The executable did not resolve on the captured PATH, but {}.{off_path}",
                    spec.tool,
                    package_phrase(target_check)
                ),
                source_record_pointer: format!(
                    "{source_name}:tools[tool={}]; {target_name}:tools[tool={}]",
                    spec.tool, spec.tool
                ),
                candidate_dependency: Some(CandidateDependency {
                    tool: spec.tool.into(),
                    package: spec.package.into(),
                    package_component: Some(spec.component.into()),
                }),
                proposed_change: crate::evidence::ProposedChange {
                    kind: "operator-path-fix".into(),
                    description: format!(
                        "Explain and fix PATH resolution for '{}' before recommending installation: the package is already reported installed. If the real target image differs, install '{}' from an enabled apt source.",
                        spec.tool, spec.package
                    ),
                    packages: vec![spec.package.into()],
                    tools: vec![spec.tool.into()],
                    patchable: false,
                },
                reason: "A missing PATH entry and a missing package are different failures; installing a package that is already installed would not fix PATH resolution.".into(),
                patchable: false,
            });
        } else {
            findings.push(Finding {
                rule_id: RULE_MISSING_EXECUTABLE.into(),
                state: ConfidenceState::Suspected,
                affected_step: affected_step(target),
                observed_fact: format!(
                    "Source run exited 0 and resolved '{}' on PATH. Target run exited {target_exit} and emitted {diag_code} for '{}'; the target executable probe did not resolve it. Target package state: {}.",
                    spec.tool, spec.tool, package_phrase(target_check)
                ),
                source_record_pointer: format!(
                    "{source_name}:tools[tool={}]; {target_name}:tools[tool={}]",
                    spec.tool, spec.tool
                ),
                candidate_dependency: Some(CandidateDependency {
                    tool: spec.tool.into(),
                    package: spec.package.into(),
                    package_component: Some(spec.component.into()),
                }),
                proposed_change: crate::evidence::ProposedChange {
                    kind: "workflow-setup-step-or-image-prerequisite".into(),
                    description: format!(
                        "Make '{}' available before the selected build step, either with an explicit workflow setup step installing allowlisted package '{}' (preferred for a single GitHub-hosted job) or as a prerequisite in the managed target image.",
                        spec.tool, spec.package
                    ),
                    packages: vec![spec.package.into()],
                    tools: vec![spec.tool.into()],
                    patchable: true,
                },
                reason: format!(
                    "The target failed with {} for '{}' while the source resolved it; the dependency is suspected but is not confirmed until a repaired target passes with equivalent outputs. Package '{}' is in Ubuntu component '{}' on supported targets{}.",
                    diag_code,
                    spec.tool,
                    spec.package,
                    spec.component,
                    if spec.component == "universe" {
                        "; the universe component must be enabled in apt sources (a configured package source is required if it is not)"
                    } else {
                        ""
                    }
                ),
                patchable: true,
            });
        }
    }

    // Any probed tool that was not needed for the failure is explicitly not a
    // confirmed dependency. This is how "probed but unused" stays visible
    // without generating a false finding.
    for tool in &target.tools {
        if !tool.resolved && !failing_tools.iter().any(|(t, _)| t == &tool.tool) {
            non_findings.push(NonFinding {
                code: "TOOL_PROBED_NOT_USED".into(),
                tool: Some(tool.tool.clone()),
                note: format!(
                    "Target could not resolve '{}', but no selected diagnostic implicated it in the build failure; no dependency is confirmed.",
                    tool.tool
                ),
            });
        }
    }

    let verdict = if unresolved {
        "needs-operator-action".to_string()
    } else if findings.iter().any(|f| f.patchable) {
        "migration-candidate".to_string()
    } else {
        "needs-operator-action".to_string()
    };
    let exit_code = if unresolved {
        EXIT_UNSUPPORTED
    } else {
        EXIT_OK
    };
    let error = if unresolved {
        Some(
            "Comparison contains unresolved findings; resolve them before generating a migration patch."
                .into(),
        )
    } else {
        None
    };

    CompareResult {
        findings,
        non_findings,
        verdict,
        exit_code,
        error,
    }
}

fn short_hash(value: &str) -> String {
    value.chars().take(12).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture::check_outputs;
    use crate::evidence::*;
    use std::collections::BTreeMap;
    use std::fs;

    fn tool(name: &str, resolved: bool) -> ToolCheck {
        let spec = spec_for_tool(name).unwrap();
        ToolCheck {
            tool: name.into(),
            executable: name.into(),
            package: spec.package.into(),
            resolved,
            resolved_via: if resolved {
                "PATH".into()
            } else {
                "not-found".into()
            },
            package_installed: if resolved { Some(true) } else { Some(false) },
            package_version: if resolved { Some("1.0".into()) } else { None },
            package_owner: "dpkg".into(),
            path_mismatch: false,
            binary_off_path: false,
            version: if resolved { Some("1.0".into()) } else { None },
            module_pip_available: None,
            module_pip_version: None,
            launcher_interpreter_version: None,
            diagnostic_codes: if resolved {
                vec![]
            } else {
                vec!["MISSING_EXECUTABLE".into()]
            },
            evidence_origin: BTreeMap::new(),
        }
    }

    fn output(dir: &std::path::Path) -> Vec<OutputCheck> {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join("index.html"), "hello").unwrap();
        check_outputs(&[dir.to_string_lossy().to_string()], &[])
    }

    fn record(
        role: Role,
        exit: i32,
        tools: Vec<ToolCheck>,
        diagnostics: Vec<Diagnostic>,
        out: Option<Vec<OutputCheck>>,
    ) -> RunRecord {
        RunRecord {
            schema_version: SCHEMA_RUN.into(),
            role,
            run_id: format!("run-{}", role.as_str()),
            started_at: "2026-12-25T00:00:00Z".into(),
            finished_at: "2026-12-25T00:00:01Z".into(),
            duration_ms: 10,
            repository: RepositoryInfo {
                revision: Some("abc123".into()),
                tracked_changes: TrackedChanges {
                    status: "clean".into(),
                    changed_files: vec![],
                },
            },
            build_input_digest: Some("digest-1".into()),
            workflow: Some(WorkflowInfo {
                path: ".github/workflows/pages.yml".into(),
                sha256: "wf".into(),
                job_id: "deploy".into(),
                job_name: None,
                runner_label: "ubuntu-22.04".into(),
            }),
            selected_step: Some(SelectedStep {
                index: 4,
                name: "Build site".into(),
                run: "bash site/build.sh".into(),
                output_dirs: vec!["site/dist".into()],
                output_excludes: vec![],
                job_line_start: 12,
                job_line_end: 25,
                runner_line: 14,
                build_step_line: 24,
            }),
            command: CommandInfo {
                redacted_argv: vec!["bash".into(), "site/build.sh".into()],
                display: "bash site/build.sh".into(),
                fingerprint: Some("fp-1".into()),
            },
            environment: EnvironmentInfo {
                os_id: "ubuntu".into(),
                os_version_id: "24.04".into(),
                os_pretty_name: "Ubuntu 24.04".into(),
                architecture: "x86_64".into(),
                runner_kind: "emulated".into(),
                image_identifier: Some("emulated:ubuntu-24.04".into()),
                evidence_origin: BTreeMap::new(),
            },
            tools,
            executed_tools: vec![],
            child: ChildResult {
                exit_code: Some(exit),
                signal: None,
                success: exit == 0,
                cancelled: false,
                internal_failure: None,
            },
            declared_outputs: out.unwrap_or_default(),
            diagnostics,
            capture: CaptureCompleteness {
                complete: true,
                stdout_truncated: false,
                stderr_truncated: false,
                gaps: vec![],
            },
            evidence_origin: BTreeMap::new(),
            imported_from: None,
            raw_logs: RawLogInfo::default(),
            synthetic: true,
        }
    }

    #[test]
    fn missing_rsync_is_one_suspected_patchable_dependency() {
        let dir = tempfile::tempdir().unwrap();
        let outs = output(&dir.path().join("site"));
        let src = record(
            Role::Source,
            0,
            vec![
                tool("rsync", true),
                tool("jq", false),
                tool("python3", false),
                tool("pip3", false),
            ],
            vec![],
            Some(outs.clone()),
        );
        let tgt = record(
            Role::Target,
            127,
            vec![
                tool("rsync", false),
                tool("jq", false),
                tool("python3", false),
                tool("pip3", false),
            ],
            vec![Diagnostic {
                code: "MISSING_EXECUTABLE".into(),
                tool: Some("rsync".into()),
                message: "fixed".into(),
            }],
            Some(outs),
        );
        let result = compare_records(&src, &tgt, "old.json", "new.json");
        assert_eq!(result.exit_code, 0);
        assert_eq!(result.findings.len(), 1);
        assert_eq!(result.findings[0].rule_id, RULE_MISSING_EXECUTABLE);
        assert_eq!(result.findings[0].state, ConfidenceState::Suspected);
        assert!(result.findings[0].patchable);
        assert!(result
            .non_findings
            .iter()
            .any(|n| n.tool.as_deref() == Some("jq")));
        assert!(result
            .non_findings
            .iter()
            .any(|n| n.tool.as_deref() == Some("python3")));
    }

    #[test]
    fn probed_but_unused_tool_is_not_a_finding() {
        let dir = tempfile::tempdir().unwrap();
        let outs = output(&dir.path().join("site"));
        let src = record(
            Role::Source,
            0,
            vec![tool("rsync", true), tool("jq", true)],
            vec![],
            Some(outs.clone()),
        );
        // Target succeeds with identical output; jq is probed but never used in a failure.
        let tgt = record(
            Role::Target,
            0,
            vec![tool("rsync", true), tool("jq", false)],
            vec![],
            Some(outs),
        );
        let result = compare_records(&src, &tgt, "old.json", "new.json");
        assert_eq!(result.exit_code, 0);
        assert!(result.findings.is_empty());
        assert!(result
            .non_findings
            .iter()
            .any(|n| n.tool.as_deref() == Some("jq")));
    }

    #[test]
    fn installed_package_not_on_path_explains_resolution_first() {
        let dir = tempfile::tempdir().unwrap();
        let outs = output(&dir.path().join("site"));
        let src = record(
            Role::Source,
            0,
            vec![tool("rsync", true)],
            vec![],
            Some(outs.clone()),
        );
        let mut t = tool("rsync", false);
        t.package_installed = Some(true);
        t.path_mismatch = true;
        t.binary_off_path = true;
        let tgt = record(
            Role::Target,
            127,
            vec![t],
            vec![Diagnostic {
                code: "MISSING_EXECUTABLE".into(),
                tool: Some("rsync".into()),
                message: "fixed".into(),
            }],
            Some(outs),
        );
        let result = compare_records(&src, &tgt, "old.json", "new.json");
        assert_eq!(result.findings.len(), 1);
        assert_eq!(result.findings[0].rule_id, RULE_PATH_MISMATCH);
        assert_eq!(result.findings[0].state, ConfidenceState::Observed);
        assert!(!result.findings[0].patchable);
        assert!(result.findings[0].reason.contains("PATH"));
        assert!(result.findings[0].observed_fact.contains("installed"));
    }

    #[test]
    fn target_exit_zero_but_different_output_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        let source_out = output(&dir.path().join("source-site"));
        let target_dir = dir.path().join("target-site");
        fs::create_dir_all(&target_dir).unwrap();
        fs::write(target_dir.join("index.html"), "different").unwrap();
        // Both checks intentionally have the same declared path string.
        let mut target_out = check_outputs(&[target_dir.to_string_lossy().to_string()], &[]);
        target_out[0].path = source_out[0].path.clone();
        let src = record(
            Role::Source,
            0,
            vec![tool("rsync", true)],
            vec![],
            Some(source_out),
        );
        let tgt = record(
            Role::Target,
            0,
            vec![tool("rsync", true)],
            vec![],
            Some(target_out),
        );
        let result = compare_records(&src, &tgt, "old.json", "new.json");
        assert_eq!(result.exit_code, 0);
        assert_eq!(result.findings[0].rule_id, RULE_OUTPUT_MISMATCH);
        assert!(!result.findings[0].patchable);
    }

    #[test]
    fn dirty_revision_and_changed_command_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let outs = output(&dir.path().join("site"));
        let src = record(
            Role::Source,
            0,
            vec![tool("rsync", true)],
            vec![],
            Some(outs.clone()),
        );
        let mut dirty = record(
            Role::Target,
            127,
            vec![tool("rsync", false)],
            vec![],
            Some(outs.clone()),
        );
        dirty.repository.tracked_changes.status = "dirty".into();
        assert_eq!(
            compare_records(&src, &dirty, "old.json", "new.json").exit_code,
            3
        );

        let mut changed = record(
            Role::Target,
            127,
            vec![tool("rsync", false)],
            vec![],
            Some(outs),
        );
        changed.command.fingerprint = Some("different".into());
        assert_eq!(
            compare_records(&src, &changed, "old.json", "new.json").exit_code,
            3
        );
    }

    #[test]
    fn missing_pip_launcher_but_working_module_is_not_auto_patchable() {
        let dir = tempfile::tempdir().unwrap();
        let outs = output(&dir.path().join("site"));
        let src = record(
            Role::Source,
            0,
            vec![tool("pip3", true), tool("python3", true)],
            vec![],
            Some(outs.clone()),
        );
        let mut py = tool("python3", true);
        py.module_pip_available = Some(true);
        py.module_pip_version = Some("24.0".into());
        let mut tgt = record(
            Role::Target,
            127,
            vec![tool("pip3", false), py],
            vec![Diagnostic {
                code: "MISSING_EXECUTABLE".into(),
                tool: Some("pip3".into()),
                message: "fixed".into(),
            }],
            Some(outs),
        );
        tgt.command.redacted_argv = vec!["bash".into(), "site/build.sh".into()];
        let result = compare_records(&src, &tgt, "old.json", "new.json");
        assert_eq!(result.findings.len(), 1);
        assert_eq!(result.findings[0].rule_id, RULE_INTERPRETER_MISMATCH);
        assert_eq!(result.findings[0].state, ConfidenceState::Observed);
        assert!(!result.findings[0].patchable);
        assert!(result.findings[0].observed_fact.contains("python3 -m pip"));
        assert!(result.findings[0]
            .proposed_change
            .description
            .contains("Do not change the system Python"));
    }

    #[test]
    fn mislabeled_target_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let outs = output(&dir.path().join("site"));
        let src = record(
            Role::Source,
            0,
            vec![tool("rsync", true)],
            vec![],
            Some(outs.clone()),
        );
        let mut wrong = record(
            Role::Target,
            127,
            vec![tool("rsync", false)],
            vec![],
            Some(outs),
        );
        wrong.role = Role::Source;
        let result = compare_records(&src, &wrong, "old.json", "new.json");
        assert_eq!(result.exit_code, 3);
        assert!(result.findings[0].observed_fact.contains("role"));
    }
}
