//! Verification of a repaired record against a migration report.
//!
//! This verifies the build command and declared outputs. It deliberately
//! separates build-command verification from an actual workflow run, and an
//! emulation/local/imported/synthetic record can never earn a hosted-runner
//! badge.

use crate::error::{AppError, AppResult};
use crate::evidence::{
    validate_findings_schema, FindingsFile, Manifest, PatchRef, RecordRef, Role, RunRecord,
    SetupDelta, VerificationCheck, VerificationSummary, SCHEMA_MANIFEST,
};
use crate::patch::{validate_declared_patch, IMAGE_RECIPE_NAME, MANUAL_WORKFLOW_NAME};
use crate::report::{render_report, write_report_dir};
use crate::util::{basename, json_bytes_pretty, now_utc, read_json, sha256_hex};
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct VerifyOptions {
    pub migration_dir: PathBuf,
    pub repaired_path: PathBuf,
    pub patch_path: PathBuf,
    pub out_dir: PathBuf,
}

#[derive(Debug)]
pub struct VerifyOutcome {
    pub verified: bool,
    pub verification_level: String,
    pub actual_hosted_runner_badge: bool,
    pub checks: Vec<VerificationCheck>,
    pub out_dir: PathBuf,
}

fn check(id: &str, ok: bool, detail: impl Into<String>) -> VerificationCheck {
    VerificationCheck {
        id: id.into(),
        status: if ok { "pass".into() } else { "fail".into() },
        detail: detail.into(),
    }
}

fn outputs_equivalent(source: &RunRecord, repaired: &RunRecord) -> Result<(), String> {
    if source.declared_outputs.is_empty() {
        return Err("source has no declared output checks".into());
    }
    for rep_extra in &repaired.declared_outputs {
        if !source
            .declared_outputs
            .iter()
            .any(|s| s.path == rep_extra.path)
        {
            return Err(format!(
                "repaired record has an extra declared output '{}' not present in source",
                rep_extra.path
            ));
        }
    }
    for src in &source.declared_outputs {
        let Some(rep) = repaired.output(&src.path) else {
            return Err(format!(
                "repaired record is missing declared output '{}'",
                src.path
            ));
        };
        if src.is_empty() {
            return Err(format!("source declared output '{}' is empty", src.path));
        }
        if rep.is_empty() {
            return Err(format!(
                "repaired declared output '{}' is empty (file_count={})",
                src.path, rep.file_count
            ));
        }
        if src.file_count != rep.file_count {
            return Err(format!(
                "declared output '{}' file count differs: source={}, repaired={}",
                src.path, src.file_count, rep.file_count
            ));
        }
        for sf in &src.files {
            match rep.files.iter().find(|f| f.path == sf.path) {
                Some(rf) if rf.sha256 == sf.sha256 => {}
                Some(_) => {
                    return Err(format!(
                        "{}/{} sha256 differs between source and repaired",
                        src.path, sf.path
                    ))
                }
                None => {
                    return Err(format!(
                        "{}/{} is present in source but missing from repaired",
                        src.path, sf.path
                    ))
                }
            }
        }
        for rf in &rep.files {
            if !src.files.iter().any(|f| f.path == rf.path) {
                return Err(format!(
                    "{}/{} is present in repaired but missing from source",
                    src.path, rf.path
                ));
            }
        }
    }
    Ok(())
}

fn workflow_compatible(
    source: &RunRecord,
    target: &RunRecord,
    repaired: &RunRecord,
) -> Result<(), String> {
    let sw = source
        .workflow
        .as_ref()
        .ok_or("source workflow identity is missing")?;
    let tw = target
        .workflow
        .as_ref()
        .ok_or("target workflow identity is missing")?;
    let rw = repaired
        .workflow
        .as_ref()
        .ok_or("repaired workflow identity is missing")?;
    if sw.path != tw.path || sw.path != rw.path {
        return Err("workflow path differs between source, target and repaired records".into());
    }
    if sw.job_id != tw.job_id || sw.job_id != rw.job_id {
        return Err("job id differs between source, target and repaired records".into());
    }
    let ss = source
        .selected_step
        .as_ref()
        .ok_or("source selected step is missing")?;
    let ts = target
        .selected_step
        .as_ref()
        .ok_or("target selected step is missing")?;
    let rs = repaired
        .selected_step
        .as_ref()
        .ok_or("repaired selected step is missing")?;
    if ss.name != ts.name || ss.name != rs.name {
        return Err("selected step name differs between records".into());
    }
    if ss.run != ts.run || ss.run != rs.run {
        return Err("selected step run command differs between records".into());
    }
    Ok(())
}

fn same_optional(a: &Option<String>, b: &Option<String>) -> bool {
    matches!((a, b), (Some(x), Some(y)) if !x.is_empty() && x == y)
}

pub fn verify(opts: &VerifyOptions) -> AppResult<VerifyOutcome> {
    // --- Load and integrity-check the migration directory -----------------
    let manifest_path = opts.migration_dir.join("manifest.json");
    let findings_path = opts.migration_dir.join("findings.json");
    let report_path = opts.migration_dir.join("report.html");

    let manifest: Manifest = read_json(&manifest_path, "migration manifest")?;
    manifest.validate_schema("migration manifest")?;
    let findings: FindingsFile = read_json(&findings_path, "findings")?;
    validate_findings_schema(&findings, "findings")?;

    let findings_bytes = fs::read(&findings_path).map_err(|e| {
        AppError::verification(format!("cannot read {}: {e}", findings_path.display()))
    })?;
    let report_bytes = fs::read(&report_path).map_err(|e| {
        AppError::verification(format!("cannot read {}: {e}", report_path.display()))
    })?;
    let repaired_bytes = fs::read(&opts.repaired_path).map_err(|e| {
        AppError::verification(format!(
            "cannot read repaired record '{}': {e}",
            opts.repaired_path.display()
        ))
        .with_next("run vestigium capture --role repaired --out fixed.json -- bash site/build.sh")
    })?;
    let patch_bytes = fs::read(&opts.patch_path).map_err(|e| {
        AppError::verification(format!(
            "cannot read candidate patch '{}': {e}",
            opts.patch_path.display()
        ))
    })?;
    let repaired: RunRecord = serde_json::from_slice(&repaired_bytes).map_err(|e| {
        AppError::verification(format!(
            "cannot parse repaired record '{}': {e}",
            opts.repaired_path.display()
        ))
    })?;
    if repaired.schema_version != crate::evidence::SCHEMA_RUN {
        return Err(AppError::verification(format!(
            "repaired record uses schema '{}'; expected '{}'.",
            repaired.schema_version,
            crate::evidence::SCHEMA_RUN
        )));
    }

    let source = &manifest.records.source;
    let target = &manifest.records.target;
    let patch_text = String::from_utf8_lossy(&patch_bytes).into_owned();
    let patch_sha = sha256_hex(&patch_bytes);

    let candidate_fix = manifest.candidate_fix.clone();
    let patch_ref: Option<PatchRef> = candidate_fix.as_ref().and_then(|c| c.patch.clone());

    let mut checks: Vec<VerificationCheck> = Vec::new();
    let mut unknowns: Vec<String> = Vec::new();

    // Integrity of report directory / patch
    let findings_intact = sha256_hex(&findings_bytes) == manifest.findings_sha256;
    let report_intact = sha256_hex(&report_bytes) == manifest.report_sha256;
    checks.push(check(
        "migration_integrity",
        findings_intact && report_intact,
        if findings_intact && report_intact {
            "findings.json and report.html match the hashes in manifest.json"
        } else {
            "findings.json or report.html does not match manifest hashes (mixup or manual edit)"
        },
    ));

    let patch_ref_ok = patch_ref.is_some();
    let patch_hash_ok = patch_ref
        .as_ref()
        .map(|p| p.sha256 == patch_sha)
        .unwrap_or(false);
    checks.push(check(
        "candidate_patch_integrity",
        patch_ref_ok && patch_hash_ok,
        if let Some(p) = &patch_ref {
            if p.sha256 == patch_sha {
                format!(
                    "{} matches the sha256 recorded in the migration manifest",
                    basename(&opts.patch_path)
                )
            } else {
                format!(
                    "patch sha256 {} does not match the recorded candidate patch sha256 {} (stale or mixed-up patch)",
                    short(&patch_sha),
                    short(&p.sha256)
                )
            }
        } else {
            "no candidate patch is recorded in the migration manifest".into()
        },
    ));

    // Roles
    checks.push(check(
        "roles",
        source.role == Role::Source
            && target.role == Role::Target
            && repaired.role == Role::Repaired,
        format!(
            "source={}, target={}, repaired={}",
            source.role.as_str(),
            target.role.as_str(),
            repaired.role.as_str()
        ),
    ));

    // Core build outcomes
    let source_passed = source.child.success && source.child.exit_code == Some(0);
    let target_failed =
        !target.child.success && target.child.exit_code != Some(0) && !target.child.cancelled;
    let repaired_passed =
        repaired.child.success && repaired.child.exit_code == Some(0) && !repaired.child.cancelled;
    checks.push(check(
        "source_passed",
        source_passed,
        format!(
            "source exit_code={:?}, cancelled={}",
            source.child.exit_code, source.child.cancelled
        ),
    ));
    checks.push(check(
        "target_failed",
        target_failed,
        format!(
            "target exit_code={:?}, signal={:?}, cancelled={}",
            target.child.exit_code, target.child.signal, target.child.cancelled
        ),
    ));
    checks.push(check(
        "repaired_passed",
        repaired_passed,
        format!(
            "repaired exit_code={:?}, signal={:?}, cancelled={}",
            repaired.child.exit_code, repaired.child.signal, repaired.child.cancelled
        ),
    ));

    // Target failure must be consistent with every proposed rule in the patch.
    let mut consistent = patch_ref
        .as_ref()
        .map(|p| !p.tools.is_empty())
        .unwrap_or(false);
    let mut rule_details: Vec<String> = Vec::new();
    if let Some(p) = &patch_ref {
        for tool in &p.tools {
            let finding = findings.findings.iter().find(|f| {
                f.patchable
                    && f.candidate_dependency
                        .as_ref()
                        .map(|d| &d.tool == tool)
                        .unwrap_or(false)
            });
            let diag_match = target.diagnostics.iter().any(|d| {
                d.tool.as_deref() == Some(tool.as_str())
                    && (d.code == "MISSING_EXECUTABLE" || d.code == "EXEC_FAILED")
            });
            let target_resolved = target.tool(tool).map(|t| t.resolved).unwrap_or(false);
            if let Some(f) = finding {
                let ok = diag_match && !target_resolved;
                rule_details.push(format!(
                    "{} for tool '{}': rule {}, diagnostic_match={}, target_resolved={}",
                    if ok { "consistent" } else { "not consistent" },
                    tool,
                    f.rule_id,
                    diag_match,
                    target_resolved
                ));
                if !ok {
                    consistent = false;
                }
            } else {
                consistent = false;
                rule_details.push(format!("tool '{tool}': no matching patchable finding"));
            }
        }
    }
    checks.push(check(
        "target_failure_matches_rule",
        consistent,
        if rule_details.is_empty() {
            "no candidate tools to compare".into()
        } else {
            rule_details.join("; ")
        },
    ));

    // Clean, identified, common baseline
    let revisions_clean = [source, target, &repaired]
        .iter()
        .all(|r| r.repository.tracked_changes.status == "clean" && r.repository.revision.is_some());
    let revisions_equal = source.repository.revision == target.repository.revision
        && source.repository.revision == repaired.repository.revision
        && source.repository.revision.is_some();
    checks.push(check(
        "clean_revisions",
        revisions_clean && revisions_equal,
        format!(
            "tracked status: source={}, target={}, repaired={}; revisions equal={}",
            source.repository.tracked_changes.status,
            target.repository.tracked_changes.status,
            repaired.repository.tracked_changes.status,
            revisions_equal
        ),
    ));

    let digest_ok = same_optional(&source.build_input_digest, &target.build_input_digest)
        && same_optional(&source.build_input_digest, &repaired.build_input_digest);
    checks.push(check(
        "common_build_input_digest",
        digest_ok,
        "source, target and repaired build input digests must be present and identical",
    ));
    let command_ok = same_optional(&source.command.fingerprint, &target.command.fingerprint)
        && same_optional(&source.command.fingerprint, &repaired.command.fingerprint);
    checks.push(check(
        "same_command",
        command_ok,
        format!(
            "source='{}', target='{}', repaired='{}'",
            source.command.display, target.command.display, repaired.command.display
        ),
    ));
    match workflow_compatible(source, target, &repaired) {
        Ok(()) => checks.push(check(
            "same_job_and_step",
            true,
            "workflow path, job id, selected step name and run text match",
        )),
        Err(e) => checks.push(check("same_job_and_step", false, e)),
    }

    // Image identity on target and repaired
    let target_image = target.environment.image_identifier.as_deref();
    let repaired_image = repaired.environment.image_identifier.as_deref();
    let image_ok = matches!((target_image, repaired_image), (Some(a), Some(b)) if !a.is_empty() && a == b)
        && target.environment.runner_kind == repaired.environment.runner_kind;
    checks.push(check(
        "image_identity_target_repaired",
        image_ok,
        format!(
            "target image={:?} ({}), repaired image={:?} ({})",
            target_image,
            target.environment.runner_kind,
            repaired_image,
            repaired.environment.runner_kind
        ),
    ));

    // Capture completeness
    let capture_ok =
        source.capture.complete && target.capture.complete && repaired.capture.complete;
    checks.push(check(
        "capture_complete",
        capture_ok,
        format!(
            "source={}, target={}, repaired={}",
            source.capture.complete, target.capture.complete, repaired.capture.complete
        ),
    ));

    // Declared outputs present and non-empty
    let outputs_present = !source.declared_outputs.is_empty()
        && source.declared_outputs.iter().all(|o| !o.is_empty())
        && source.declared_outputs.iter().all(|s| {
            repaired
                .output(&s.path)
                .map(|r| !r.is_empty())
                .unwrap_or(false)
        });
    checks.push(check(
        "declared_outputs_present",
        outputs_present,
        if outputs_present {
            "source and repaired outputs exist with at least one file"
        } else {
            "a declared output is missing or empty; an empty output directory cannot earn a repair"
        },
    ));
    match outputs_equivalent(source, &repaired) {
        Ok(()) => checks.push(check(
            "outputs_equivalent",
            true,
            "source and repaired declared outputs have identical file names and sha256 checksums",
        )),
        Err(e) => checks.push(check("outputs_equivalent", false, e)),
    }

    // Declared patch check
    let workflow_path = source
        .workflow
        .as_ref()
        .map(|w| w.path.clone())
        .unwrap_or_default();
    match &patch_ref {
        Some(p) => match validate_declared_patch(&patch_text, p, &workflow_path) {
            Ok(()) => checks.push(check(
                "patch_matches_declared_change",
                true,
                format!(
                    "patch contains only the declared {} change and allowlisted package(s) {}",
                    p.mode,
                    p.packages.join(", ")
                ),
            )),
            Err(e) => checks.push(check("patch_matches_declared_change", false, e.message)),
        },
        None => checks.push(check(
            "patch_matches_declared_change",
            false,
            "no candidate patch metadata in manifest",
        )),
    }

    // The candidate patch must have been proposed against the captured target
    // baseline, not against a different workflow revision.
    let source_wf_sha = source.workflow.as_ref().map(|w| w.sha256.clone());
    let target_wf_sha = target.workflow.as_ref().map(|w| w.sha256.clone());
    let baseline_ok = match (&patch_ref, &source_wf_sha, &target_wf_sha) {
        (Some(p), Some(ss), Some(ts)) => {
            ss == ts && p.source_workflow_sha256.as_deref() == Some(ss.as_str())
        }
        _ => false,
    };
    checks.push(check(
        "target_is_captured_baseline",
        baseline_ok,
        "target workflow sha256 must match the source baseline and the patch metadata",
    ));

    // Repaired workflow hash is either the captured baseline (build-command run
    // before applying the patch) or the patched workflow generated by propose.
    let fixed_wf_sha = repaired.workflow.as_ref().map(|w| w.sha256.clone());
    let workflow_hash_ok = match (&patch_ref, &fixed_wf_sha) {
        (Some(p), Some(sha)) => {
            let source_sha = p
                .source_workflow_sha256
                .clone()
                .or_else(|| source.workflow.as_ref().map(|w| w.sha256.clone()));
            let patched_sha = p.patched_workflow_sha256.clone();
            source_sha.as_deref() == Some(sha.as_str())
                || patched_sha.as_deref() == Some(sha.as_str())
        }
        _ => false,
    };
    checks.push(check(
        "repaired_workflow_hash_is_baseline_or_declared_patch",
        workflow_hash_ok,
        match (&patch_ref, &fixed_wf_sha) {
            (Some(_p), Some(sha)) => format!(
                "repaired workflow sha256 {} matches baseline or declared patched workflow",
                short(sha)
            ),
            _ => "repaired workflow hash or patch metadata is missing".into(),
        },
    ));
    if patch_ref.is_some()
        && fixed_wf_sha
            .as_deref()
            .map(|s| {
                patch_ref
                    .as_ref()
                    .and_then(|p| p.source_workflow_sha256.as_deref())
                    == Some(s)
            })
            .unwrap_or(false)
    {
        unknowns.push(
            "The repaired capture used the original workflow hash; verification covers the build command and setup delta, not execution of the patched workflow."
                .into(),
        );
    }

    // Setup delta tied to the candidate patch
    let mut setup_deltas: Vec<SetupDelta> = Vec::new();
    let mut setup_ok = true;
    let mut setup_details: Vec<String> = Vec::new();
    if let Some(p) = &patch_ref {
        for tool in &p.tools {
            let spec = crate::inventory::spec_for_tool(tool);
            let at = target.tool(tool);
            let ar = repaired.tool(tool);
            let before = at.map(|t| t.resolved).unwrap_or(false);
            let after = ar.map(|t| t.resolved).unwrap_or(false);
            let ok = !before && after;
            setup_details.push(format!(
                "{tool}: target resolved={before} -> repaired resolved={after}"
            ));
            if !ok {
                setup_ok = false;
            }
            setup_deltas.push(SetupDelta {
                tool: tool.clone(),
                package: spec
                    .map(|s| s.package.to_string())
                    .unwrap_or_else(|| p.packages.first().cloned().unwrap_or_default()),
                target_resolved: before,
                repaired_resolved: after,
                target_package_installed: at.and_then(|t| t.package_installed),
                repaired_package_installed: ar.and_then(|t| t.package_installed),
                candidate_patch_sha256: patch_sha.clone(),
            });
        }
    } else {
        setup_ok = false;
        setup_details.push("no candidate patch metadata".into());
    }
    checks.push(check(
        "setup_delta_for_candidate_patch",
        setup_ok,
        if setup_details.is_empty() {
            "no tools declared by the candidate patch".into()
        } else {
            setup_details.join("; ")
        },
    ));

    // Package installation state can remain unknown in emulations (PATH-based
    // fixtures). Keep that visible rather than claiming apt evidence.
    if setup_deltas
        .iter()
        .any(|d| d.target_package_installed.is_none() && d.repaired_package_installed.is_none())
    {
        unknowns.push(
            "Package ownership remained unknown on target and repaired; the setup delta is based on executable resolution, not a confirmed apt installation."
                .into(),
        );
    }

    let bundle_only = patch_ref
        .as_ref()
        .map(|p| p.tools.len() > 1)
        .unwrap_or(false);
    if bundle_only {
        unknowns.push(
            "Several fixes changed together; only bundle success is reported and individual dependencies are not isolated."
                .into(),
        );
    }
    if target.environment.runner_kind != "github-hosted"
        || repaired.environment.runner_kind != "github-hosted"
    {
        unknowns.push(format!(
            "Runner kinds were target='{}' and repaired='{}'; this is build-command evidence, not an actual hosted-runner run.",
            target.environment.runner_kind, repaired.environment.runner_kind
        ));
    }
    if target.imported_from.is_some() || repaired.imported_from.is_some() {
        unknowns.push(
            "Imported Undertow evidence is not independently authenticated and cannot earn a hosted-runner badge."
                .into(),
        );
    }
    if target.synthetic || repaired.synthetic || source.synthetic {
        unknowns.push("At least one record is marked synthetic (VESTIGIUM_SYNTHETIC=1), so this is demonstration evidence.".into());
    }

    let manual_src = opts.migration_dir.join(MANUAL_WORKFLOW_NAME);
    let manual_bytes_opt = fs::read(&manual_src).ok();
    checks.push(check(
        "manual_verification_workflow_present",
        manual_bytes_opt.is_some(),
        format!(
            "{} in the migration report directory",
            if manual_bytes_opt.is_some() {
                "manual-verify.yml is present"
            } else {
                "manual-verify.yml is missing"
            }
        ),
    ));

    let all_pass = checks.iter().all(|c| c.status == "pass");
    let hosted_eligible = all_pass
        && target.environment.runner_kind == "github-hosted"
        && repaired.environment.runner_kind == "github-hosted"
        && target.imported_from.is_none()
        && repaired.imported_from.is_none()
        && !target.synthetic
        && !repaired.synthetic
        && !source.synthetic
        && target_image.is_some()
        && target_image == repaired_image;
    let verification_level = if hosted_eligible {
        "hosted-runner".to_string()
    } else {
        "build-command".to_string()
    };
    let badge = hosted_eligible;

    let summary = VerificationSummary {
        verified: all_pass,
        verification_level: verification_level.clone(),
        actual_hosted_runner_badge: badge,
        workflow_verification: "not-performed".into(),
        bundle_only,
        checks: checks.clone(),
        setup_delta: setup_deltas,
        unknowns,
    };

    // --- Update findings and build final report artifacts -----------------
    let mut final_findings = findings.clone();
    final_findings.generated_at = now_utc();
    final_findings.verification = Some(summary.clone());
    if all_pass && !bundle_only {
        for f in final_findings.findings.iter_mut() {
            if f.patchable {
                f.state = crate::evidence::ConfidenceState::ConfirmedOnTarget;
            }
        }
    }
    final_findings.verdict = if all_pass {
        "verified".into()
    } else {
        "verification-failed".into()
    };

    let final_findings_bytes = json_bytes_pretty(&final_findings)?;
    let final_findings_sha = sha256_hex(&final_findings_bytes);

    // Copy the manual verification workflow and image recipe, if present.
    let mut extra_files: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    if let Some(bytes) = &manual_bytes_opt {
        extra_files.insert(MANUAL_WORKFLOW_NAME.into(), bytes.clone());
    }
    let recipe_src = opts.migration_dir.join(IMAGE_RECIPE_NAME);
    let recipe_bytes = fs::read(&recipe_src).ok();
    if let Some(bytes) = &recipe_bytes {
        extra_files.insert(IMAGE_RECIPE_NAME.into(), bytes.clone());
    }

    let mut final_manifest = manifest.clone();
    final_manifest.kind = "verification".into();
    final_manifest.generated_at = now_utc();
    final_manifest.verdict = if all_pass {
        "verified".into()
    } else {
        "verification-failed".into()
    };
    final_manifest.verification_level = Some(verification_level.clone());
    final_manifest.actual_hosted_runner_badge = badge;
    final_manifest.workflow_verification = "not-performed".into();
    final_manifest.inputs.repaired = Some(RecordRef {
        file_name: basename(&opts.repaired_path),
        role: Role::Repaired,
        sha256: sha256_hex(&repaired_bytes),
        run_id: repaired.run_id.clone(),
    });
    final_manifest.records.repaired = Some(repaired.clone());
    final_manifest.verification = Some(summary.clone());
    final_manifest.findings_sha256 = final_findings_sha.clone();
    if let Some(cfix) = final_manifest.candidate_fix.as_mut() {
        cfix.manual_workflow =
            extra_files
                .get(MANUAL_WORKFLOW_NAME)
                .map(|manual| crate::evidence::FileRef {
                    file_name: MANUAL_WORKFLOW_NAME.into(),
                    sha256: sha256_hex(manual),
                });
    }
    if let Some(recipe) = &recipe_bytes {
        if let Some(cfix) = final_manifest.candidate_fix.as_mut() {
            cfix.image_recipe = Some(crate::evidence::FileRef {
                file_name: IMAGE_RECIPE_NAME.into(),
                sha256: sha256_hex(recipe),
            });
        }
    }
    if let Some(p) = &patch_ref {
        if let Some(cfix) = final_manifest.candidate_fix.as_mut() {
            let mut updated = p.clone();
            updated.file_name = basename(&opts.patch_path);
            updated.sha256 = patch_sha.clone();
            cfix.patch = Some(updated);
        }
    }

    let report_html = render_report(
        &final_manifest,
        &final_findings,
        Some(&patch_text),
        recipe_bytes
            .as_ref()
            .map(|b| String::from_utf8_lossy(b).into_owned())
            .as_deref(),
    );
    let report_bytes = report_html.into_bytes();
    let report_sha = sha256_hex(&report_bytes);
    final_manifest.report_sha256 = report_sha.clone();
    final_manifest.content_hashes.clear();
    final_manifest
        .content_hashes
        .insert("findings.json".into(), final_findings_sha);
    final_manifest
        .content_hashes
        .insert("report.html".into(), report_sha);
    final_manifest
        .content_hashes
        .insert("candidate.patch".into(), patch_sha.clone());
    if let Some(manual) = extra_files.get(MANUAL_WORKFLOW_NAME) {
        final_manifest
            .content_hashes
            .insert(MANUAL_WORKFLOW_NAME.into(), sha256_hex(manual));
    }
    if let Some(recipe) = &recipe_bytes {
        final_manifest
            .content_hashes
            .insert(IMAGE_RECIPE_NAME.into(), sha256_hex(recipe));
    }
    final_manifest.schema_version = SCHEMA_MANIFEST.to_string();
    let final_manifest_bytes = json_bytes_pretty(&final_manifest)?;

    let mut files: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    files.insert("findings.json".into(), final_findings_bytes);
    files.insert("report.html".into(), report_bytes);
    files.insert("candidate.patch".into(), patch_bytes);
    for (name, bytes) in extra_files {
        files.insert(name, bytes);
    }
    files.insert("manifest.json".into(), final_manifest_bytes);
    write_report_dir(&opts.out_dir, &files)?;

    Ok(VerifyOutcome {
        verified: all_pass,
        verification_level,
        actual_hosted_runner_badge: badge,
        checks,
        out_dir: opts.out_dir.clone(),
    })
}

fn short(value: &str) -> String {
    value.chars().take(12).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::evidence::SelectedStep;

    #[test]
    fn workflow_compatibility_rejects_different_step() {
        let rec = |name: &str| RunRecord {
            schema_version: crate::evidence::SCHEMA_RUN.into(),
            role: Role::Source,
            run_id: "r".into(),
            started_at: String::new(),
            finished_at: String::new(),
            duration_ms: 0,
            repository: crate::evidence::RepositoryInfo {
                revision: None,
                tracked_changes: crate::evidence::TrackedChanges {
                    status: "clean".into(),
                    changed_files: vec![],
                },
            },
            build_input_digest: None,
            workflow: Some(crate::evidence::WorkflowInfo {
                path: "w.yml".into(),
                sha256: "x".into(),
                job_id: "j".into(),
                job_name: None,
                runner_label: "ubuntu-22.04".into(),
            }),
            selected_step: Some(SelectedStep {
                index: 1,
                name: name.into(),
                run: "make".into(),
                output_dirs: vec![],
                output_excludes: vec![],
                job_line_start: 0,
                job_line_end: 0,
                runner_line: 0,
                build_step_line: 0,
            }),
            command: crate::evidence::CommandInfo {
                redacted_argv: vec![],
                display: "make".into(),
                fingerprint: Some("f".into()),
            },
            environment: crate::evidence::EnvironmentInfo {
                os_id: "x".into(),
                os_version_id: "1".into(),
                os_pretty_name: "x".into(),
                architecture: "x".into(),
                runner_kind: "local".into(),
                image_identifier: None,
                evidence_origin: Default::default(),
            },
            tools: vec![],
            executed_tools: vec![],
            child: crate::evidence::ChildResult {
                exit_code: Some(0),
                signal: None,
                success: true,
                cancelled: false,
                internal_failure: None,
            },
            declared_outputs: vec![],
            diagnostics: vec![],
            capture: crate::evidence::CaptureCompleteness {
                complete: true,
                stdout_truncated: false,
                stderr_truncated: false,
                gaps: vec![],
            },
            evidence_origin: Default::default(),
            imported_from: None,
            raw_logs: Default::default(),
            synthetic: false,
        };
        let a = rec("Build");
        let b = rec("Build");
        let c = rec("Other");
        assert!(workflow_compatible(&a, &b, &a).is_ok());
        assert!(workflow_compatible(&a, &b, &c).is_err());
    }
}
