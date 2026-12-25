//! Offline report rendering and atomic report-directory finalization.
//!
//! The HTML is self-contained: inline CSS, no scripts, no images, no fonts and
//! no external links. Maud autoescapes every interpolated value.

use crate::error::{AppError, AppResult};
use crate::evidence::{FindingsFile, Manifest, RunRecord};
use crate::util::{atomic_write, redact_text, safe_sanitize, shell_quote};
use maud::{html, Html, DOCTYPE};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

const CSS: &str = r#"
:root { color-scheme: light; --ink:#17212b; --muted:#52606d; --line:#c9d2dc; --bg:#f6f8fa; --card:#ffffff; --pass:#0f6b3a; --fail:#9b1c1c; --warn:#8a5a00; --unknown:#4b5563; --accent:#1d4ed8; }
* { box-sizing: border-box; }
body { margin:0; background:var(--bg); color:var(--ink); font-family: ui-sans-serif, system-ui, -apple-system, "Segoe UI", Roboto, Helvetica, Arial, sans-serif; line-height:1.45; }
main { max-width: 1120px; margin: 0 auto; padding: 1.25rem 1.25rem 3rem; }
h1 { font-size:1.55rem; margin:.2rem 0 .6rem; }
h2 { font-size:1.15rem; margin:1.8rem 0 .6rem; padding-bottom:.3rem; border-bottom:2px solid var(--line); }
h3 { font-size:1rem; margin:1rem 0 .35rem; }
p { margin:.4rem 0; }
code, pre { font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, "Liberation Mono", monospace; }
code { font-size:.9em; overflow-wrap:anywhere; }
pre { background:#0f172a; color:#e6edf7; padding:.8rem; border-radius:6px; overflow-x:auto; font-size:.84rem; line-height:1.4; }
pre code { color:inherit; }
.meta { color:var(--muted); font-size:.9rem; }
.top { background:var(--card); border:2px solid var(--ink); border-radius:8px; padding:1rem; margin:.8rem 0 1rem; }
.top-grid { display:grid; grid-template-columns: repeat(auto-fit, minmax(220px, 1fr)); gap:.75rem; }
.top-cell { border-left:4px solid var(--line); padding-left:.6rem; }
.top-cell .k { display:block; font-size:.72rem; letter-spacing:.06em; text-transform:uppercase; color:var(--muted); font-weight:700; }
.top-cell .v { display:block; font-weight:650; overflow-wrap:anywhere; }
.banner { padding:.6rem .8rem; border:2px solid var(--warn); background:#fff8e6; border-radius:6px; margin:.6rem 0; font-weight:600; }
.banner.bad { border-color:var(--fail); background:#fff1f1; }
.banner.ok { border-color:var(--pass); background:#eefaf2; }
.banner.info { border-color:var(--accent); background:#eef4ff; }
table { width:100%; border-collapse:collapse; background:var(--card); margin:.5rem 0 1rem; font-size:.9rem; }
th, td { text-align:left; vertical-align:top; padding:.45rem .55rem; border:1px solid var(--line); overflow-wrap:anywhere; }
th { background:#eef2f6; font-size:.78rem; letter-spacing:.03em; text-transform:uppercase; }
.status { font-weight:800; white-space:nowrap; }
.status.pass { color:var(--pass); }
.status.fail { color:var(--fail); }
.status.warn { color:var(--warn); }
.status.unknown { color:var(--unknown); }
.hash { font-size:.78rem; word-break:break-all; }
.card { background:var(--card); border:1px solid var(--line); border-left:5px solid var(--accent); border-radius:6px; padding:.75rem .9rem; margin:.7rem 0; }
.card.fail { border-left-color:var(--fail); }
.card.warn { border-left-color:var(--warn); }
.card.ok { border-left-color:var(--pass); }
.kv { display:grid; grid-template-columns: 170px 1fr; gap:.2rem .6rem; font-size:.9rem; }
.kv dt { font-weight:700; color:var(--muted); }
.kv dd { margin:0; overflow-wrap:anywhere; }
pre.numbered { background:#ffffff; color:var(--ink); border:1px solid var(--line); padding:0; overflow-x:auto; }
pre.numbered .ln { display:inline-block; min-width:3.2rem; padding-right:.7rem; text-align:right; color:var(--muted); user-select:none; border-right:1px solid var(--line); margin-right:.7rem; }
pre.numbered .add { background:#e9f9ef; display:block; }
pre.numbered .del { background:#fff0f0; display:block; }
pre.numbered .ctx { display:block; }
ul.tight { margin:.3rem 0; padding-left:1.25rem; }
ul.tight li { margin:.2rem 0; overflow-wrap:anywhere; }
footer { margin-top:2rem; color:var(--muted); font-size:.82rem; border-top:1px solid var(--line); padding-top:.7rem; }
@media print {
  :root { --bg:#ffffff; --card:#ffffff; }
  body { background:#ffffff; color:#000000; font-size:10.5pt; }
  main { max-width:none; padding:0; }
  .top { break-inside:avoid; border-color:#000000; }
  h2 { break-after:avoid; }
  table, pre, .card { break-inside:avoid; }
  pre { white-space:pre-wrap; }
  pre.numbered { background:#ffffff; color:#000000; }
  pre.numbered .add { background:#ffffff; }
  pre.numbered .del { background:#ffffff; }
  a { color:#000000; text-decoration:none; }
}
"#;

fn safe(value: &str) -> String {
    let sanitized = safe_sanitize(value);
    redact_text(&sanitized)
}

fn exit_word(record: &RunRecord) -> String {
    match (record.child.exit_code, record.child.signal) {
        (Some(code), _) => format!("exit {code}"),
        (None, Some(sig)) => format!("signal {sig}"),
        (None, None) => "no exit status".into(),
    }
}

fn status_class(word: &str) -> &'static str {
    let w = word.to_ascii_uppercase();
    if w.contains("PASS") || w.contains("EQUAL") || w.contains("VERIFIED") || w.contains("COMPLETE")
    {
        "pass"
    } else if w.contains("FAIL") || w.contains("DIFFERS") || w.contains("INCOMPLETE") {
        "fail"
    } else if w.contains("NOT ") || w.contains("UNKNOWN") || w.contains("MISSING") {
        "unknown"
    } else {
        "warn"
    }
}

struct RunRow {
    role: String,
    command: String,
    exit: String,
    duration: String,
    environment: String,
    image: String,
    diagnostics: String,
    synthetic: String,
    imported: String,
}

fn run_row(record: &RunRecord) -> RunRow {
    let diagnostics = if record.diagnostics.is_empty() {
        "none".to_string()
    } else {
        record
            .diagnostics
            .iter()
            .map(|d| match &d.tool {
                Some(t) => format!("{}:{}", d.code, t),
                None => d.code.clone(),
            })
            .collect::<Vec<_>>()
            .join(", ")
    };
    RunRow {
        role: record.role.as_str().to_string(),
        command: safe(&record.command.display),
        exit: exit_word(record),
        duration: format!("{} ms", record.duration_ms),
        environment: format!(
            "{} / {} / {}",
            safe(&record.environment.os_pretty_name),
            safe(&record.environment.architecture),
            safe(&record.environment.runner_kind)
        ),
        image: record
            .environment
            .image_identifier
            .as_deref()
            .map(safe)
            .unwrap_or_else(|| "unknown".into()),
        diagnostics,
        synthetic: if record.synthetic { "yes" } else { "no" }.into(),
        imported: record
            .imported_from
            .as_ref()
            .map(|i| {
                format!(
                    "{} ({}), not independently authenticated",
                    i.format, i.export_file_name
                )
            })
            .unwrap_or_else(|| "no".into()),
    }
}

fn output_file<'a>(
    record: &'a RunRecord,
    root: &str,
    rel: &str,
) -> Option<&'a crate::evidence::OutputFile> {
    record.output(root)?.files.iter().find(|f| f.path == rel)
}

struct OutputRow {
    path: String,
    source: String,
    target: String,
    repaired: String,
    status: String,
}

fn output_rows(manifest: &Manifest) -> Vec<OutputRow> {
    let source = &manifest.records.source;
    let target = &manifest.records.target;
    let repaired = manifest.records.repaired.as_ref();
    let mut rows = Vec::new();
    let mut roots: BTreeSet<String> = BTreeSet::new();
    for rec in [Some(source), Some(target), repaired].into_iter().flatten() {
        for out in &rec.declared_outputs {
            roots.insert(out.path.clone());
        }
    }
    for root in roots {
        let mut files: BTreeSet<String> = BTreeSet::new();
        for rec in [Some(source), Some(target), repaired].into_iter().flatten() {
            if let Some(out) = rec.output(&root) {
                for f in &out.files {
                    files.insert(f.path.clone());
                }
            }
        }
        for rel in files {
            let src = output_file(source, &root, &rel).map(|f| f.sha256.clone());
            let tgt = output_file(target, &root, &rel).map(|f| f.sha256.clone());
            let rep = repaired.and_then(|r| output_file(r, &root, &rel).map(|f| f.sha256.clone()));
            let status = if let Some(rep) = &rep {
                match (&src, rep) {
                    (Some(s), r) if s == r => "EQUAL".to_string(),
                    (Some(_), _) => "DIFFERS".to_string(),
                    (None, _) => "MISSING-IN-SOURCE".to_string(),
                }
            } else {
                match (&src, &tgt) {
                    (Some(s), Some(t)) if s == t => "EQUAL".to_string(),
                    (Some(_), Some(_)) => "DIFFERS".to_string(),
                    (Some(_), None) => "MISSING-ON-TARGET".to_string(),
                    (None, _) => "MISSING-IN-SOURCE".to_string(),
                }
            };
            let display = |v: &Option<String>| match v {
                Some(h) => h.clone(),
                None => "missing".to_string(),
            };
            rows.push(OutputRow {
                path: format!("{root}/{rel}"),
                source: display(&src),
                target: display(&tgt),
                repaired: display(&rep),
                status,
            });
        }
    }
    rows
}

fn collect_unknowns(manifest: &Manifest, findings: &FindingsFile) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut push = |s: String| {
        if !out.contains(&s) {
            out.push(s);
        }
    };
    let mut add_run = |label: &str, rec: &RunRecord| {
        for g in &rec.capture.gaps {
            push(format!("{label}: {}", safe(g)));
        }
        if rec.capture.stdout_truncated || rec.capture.stderr_truncated {
            push(format!(
                "{label}: build output was truncated at the capture bound."
            ));
        }
        if !rec.capture.complete && rec.capture.gaps.is_empty() {
            push(format!("{label}: capture marked itself incomplete."));
        }
        if let Some(import) = &rec.imported_from {
            push(format!(
                "{label}: {} ({}), not independently authenticated.",
                safe(&import.format),
                safe(&import.export_file_name)
            ));
        }
        for tool in &rec.tools {
            if tool.package_installed.is_none() && !tool.resolved {
                push(format!(
                    "{label}: package ownership for '{}' is unknown (dpkg-query unavailable or unmapped).",
                    tool.tool
                ));
            }
        }
    };
    add_run("source", &manifest.records.source);
    add_run("target", &manifest.records.target);
    if let Some(r) = &manifest.records.repaired {
        add_run("repaired", r);
    }
    for f in &findings.findings {
        if let Some(dep) = &f.candidate_dependency {
            if manifest
                .records
                .target
                .tool(&dep.tool)
                .map(|t| t.package_installed.is_none())
                .unwrap_or(false)
            {
                push(format!(
                    "target: package ownership for '{}' is unknown; package install is a candidate, not a confirmed apt fix.",
                    dep.tool
                ));
            }
        }
    }
    if let Some(v) = &manifest.verification {
        for u in &v.unknowns {
            push(safe(u));
        }
    }
    out
}

fn rendering_lines(text: &str) -> Vec<&str> {
    if text.is_empty() {
        Vec::new()
    } else {
        text.lines().collect()
    }
}

/// Render the complete offline HTML report.
pub fn render_report(
    manifest: &Manifest,
    findings: &FindingsFile,
    patch_text: Option<&str>,
    image_recipe: Option<&str>,
) -> String {
    let source = &manifest.records.source;
    let target = &manifest.records.target;
    let repaired = manifest.records.repaired.as_ref();
    let _ = (source, target, repaired);

    let workflow_path = source
        .workflow
        .as_ref()
        .map(|w| w.path.clone())
        .unwrap_or_else(|| "unknown".into());
    let job_id = source
        .workflow
        .as_ref()
        .map(|w| w.job_id.clone())
        .unwrap_or_else(|| "unknown".into());
    let step_name = source
        .selected_step
        .as_ref()
        .map(|s| s.name.clone())
        .unwrap_or_else(|| "unknown".into());
    let source_label = source
        .workflow
        .as_ref()
        .map(|w| w.runner_label.clone())
        .unwrap_or_else(|| "unknown".into());
    let target_label = findings
        .candidate_fix
        .as_ref()
        .map(|c| c.target_runner_label.clone())
        .unwrap_or_else(|| "not selected".into());
    let source_image = source
        .environment
        .image_identifier
        .as_deref()
        .map(safe)
        .unwrap_or_else(|| "unknown".into());
    let target_image = target
        .environment
        .image_identifier
        .as_deref()
        .map(safe)
        .unwrap_or_else(|| "unknown".into());
    let source_runner_kind = safe(&source.environment.runner_kind);
    let target_runner_kind = safe(&target.environment.runner_kind);
    let verification_level = match &manifest.verification_level {
        Some(level) if level == "hosted-runner" => {
            "hosted-runner build-command evidence".to_string()
        }
        Some(_) => "build-command evidence (not an actual hosted-runner workflow run)".to_string(),
        None => "not yet verified".to_string(),
    };
    let hosted_badge = manifest.actual_hosted_runner_badge;
    let synthetic =
        source.synthetic || target.synthetic || repaired.map(|r| r.synthetic).unwrap_or(false);
    let any_imported = source.imported_from.is_some()
        || target.imported_from.is_some()
        || repaired.map(|r| r.imported_from.is_some()).unwrap_or(false);

    let run_rows: Vec<RunRow> = [Some(source), Some(target), repaired]
        .into_iter()
        .flatten()
        .map(run_row)
        .collect();

    let source_ok = source.child.success && source.child.exit_code == Some(0);
    let target_failed = !target.child.success || target.child.exit_code != Some(0);
    let repaired_ok = repaired
        .map(|r| r.child.success && r.child.exit_code == Some(0))
        .unwrap_or(false);
    let rows_out = output_rows(manifest);
    let outputs_equal = !rows_out.is_empty() && rows_out.iter().all(|r| r.status == "EQUAL");
    let status_rows: Vec<(String, String, String)> = vec![
        (
            "Source build".into(),
            if source_ok {
                "PASS".into()
            } else {
                "FAIL".into()
            },
            format!("{} · {}", exit_word(source), safe(&source.command.display)),
        ),
        (
            "Target build".into(),
            if target_failed {
                "FAIL (observed)".into()
            } else {
                "PASS".into()
            },
            format!("{} · {}", exit_word(target), safe(&target.command.display)),
        ),
        (
            "Target diagnosis".into(),
            if findings.findings.is_empty() {
                "NONE".into()
            } else {
                findings
                    .findings
                    .iter()
                    .map(|f| format!("{} [{}]", f.rule_id, f.state.as_str()))
                    .collect::<Vec<_>>()
                    .join("; ")
            },
            format!(
                "{} finding(s), {} non-finding(s)",
                findings.findings.len(),
                findings.non_findings.len()
            ),
        ),
        (
            "Declared outputs".into(),
            if source.declared_outputs.is_empty() {
                "NOT CHECKED".into()
            } else if outputs_equal {
                "EQUAL".into()
            } else {
                "DIFFERS".into()
            },
            if rows_out.is_empty() {
                "no output files recorded".into()
            } else {
                format!("{} file comparison(s)", rows_out.len())
            },
        ),
        (
            "Repaired build".into(),
            if repaired.is_none() {
                "NOT RUN".into()
            } else if repaired_ok {
                "PASS".into()
            } else {
                "FAIL".into()
            },
            repaired
                .map(exit_word)
                .unwrap_or_else(|| "no repaired record".into()),
        ),
        (
            "Verification".into(),
            match &manifest.verification {
                Some(v) if v.verified => "VERIFIED".into(),
                Some(_) => "FAILED".into(),
                None => "NOT RUN".into(),
            },
            verification_level.clone(),
        ),
    ];

    let unknowns = collect_unknowns(manifest, findings);
    let patch_lines = patch_text.map(rendering_lines).unwrap_or_default();
    let recipe_lines = image_recipe.map(rendering_lines).unwrap_or_default();
    let candidate_fix = findings.candidate_fix.as_ref();
    let patch_present = patch_text.is_some();
    let mut exclusions: Vec<String> = Vec::new();
    for rec in [Some(source), Some(target), repaired].into_iter().flatten() {
        if let Some(step) = &rec.selected_step {
            for e in &step.output_excludes {
                let item = format!("configured exclusion: {}", e);
                if !exclusions.contains(&item) {
                    exclusions.push(item);
                }
            }
        }
        for out in &rec.declared_outputs {
            for e in &out.excluded {
                let item = format!("excluded output file: {}", e);
                if !exclusions.contains(&item) {
                    exclusions.push(item);
                }
            }
        }
    }
    let packages_for_rollback: Vec<String> = candidate_fix
        .map(|c| c.packages.clone())
        .unwrap_or_else(|| {
            findings
                .findings
                .iter()
                .flat_map(|f| f.proposed_change.packages.clone())
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect()
        });

    let target_for_cmd = candidate_fix
        .map(|c| c.target_runner_label.clone())
        .unwrap_or_else(|| "ubuntu-26.04".into());
    let source_file = manifest.inputs.source.file_name.clone();
    let target_file = manifest.inputs.target.file_name.clone();
    let repaired_file = manifest
        .inputs
        .repaired
        .as_ref()
        .map(|r| r.file_name.clone())
        .unwrap_or_else(|| "fixed.json".into());
    let patch_file = candidate_fix
        .and_then(|c| c.patch.as_ref())
        .map(|p| p.file_name.clone())
        .unwrap_or_else(|| "candidate.patch".into());
    let mut rollback_text = String::new();
    rollback_text
        .push_str("# 1. Restore the workflow file if the patch was applied in this checkout.\n");
    rollback_text.push_str(&format!(
        "git checkout -- {}\n",
        shell_quote(&workflow_path)
    ));
    rollback_text
        .push_str("# 2. Remove the copied manual verification workflow if you added it.\n");
    rollback_text.push_str("rm -f .github/workflows/manual-verify.yml\n");
    if !packages_for_rollback.is_empty() {
        rollback_text.push_str(
            "# 3. On a disposable target image only, remove packages the setup step added.\n",
        );
        rollback_text.push_str(&format!(
            "sudo apt-get remove -y {}\n",
            packages_for_rollback.join(" ")
        ));
    }
    rollback_text.push_str("# 4. Remove generated local reports.\n");
    rollback_text.push_str("rm -rf migration final");
    let rerun_text = format!(
        "vestigium compare {} {} --out migration\nvestigium propose migration --target {} --out {}\nvestigium capture --role repaired --out {} -- bash site/build.sh\nvestigium verify migration {} --patch {} --out final",
        shell_quote(&source_file),
        shell_quote(&target_file),
        shell_quote(&target_for_cmd),
        shell_quote(&patch_file),
        shell_quote(&repaired_file),
        shell_quote(&repaired_file),
        shell_quote(&patch_file)
    );

    let html = html! {
        (DOCTYPE)
        html lang="en" {
            head {
                meta charset="utf-8";
                meta name="viewport" content="width=device-width, initial-scale=1";
                meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline';";
                title { "Vestigium migration report" }
                style { (Html::from_already_escaped_const(CSS)) }
            }
            body {
                main {
                    h1 { "Vestigium migration report" }
                    p.meta {
                        "Report kind: " (safe(&manifest.kind))
                        " · Generated " (safe(&manifest.generated_at))
                        " · Migration ID " (safe(&manifest.migration_id))
                    }

                    @if synthetic {
                        div.banner { "SYNTHETIC DATA: at least one record was captured with VESTIGIUM_SYNTHETIC=1. This is a demonstration report, not a customer run." }
                    }
                    @if any_imported {
                        div.banner.info { "IMPORTED EVIDENCE: one or more records came from an Undertow v1 export. Imported evidence is never independently authenticated." }
                    }

                    section.top aria-label="Summary" {
                        div.top-grid {
                            div.top-cell {
                                span.k { "Job" }
                                span.v { (safe(&job_id)) " / " (safe(&workflow_path)) " / " (safe(&step_name)) }
                            }
                            div.top-cell {
                                span.k { "Source image" }
                                span.v { (safe(&source_label)) }
                                span.meta { "captured image: " (source_image.clone()) " · runner kind: " (source_runner_kind.clone()) }
                            }
                            div.top-cell {
                                span.k { "Target image" }
                                span.v { (safe(&target_label)) }
                                span.meta { "captured image: " (target_image.clone()) " · runner kind: " (target_runner_kind.clone()) }
                            }
                            div.top-cell {
                                span.k { "Verdict" }
                                span.v { (safe(&manifest.verdict)) }
                            }
                            div.top-cell {
                                span.k { "Verification level" }
                                span.v { (verification_level.clone()) }
                                span.meta {
                                    @if hosted_badge {
                                        "Hosted-runner badge: YES (captured build command on hosted runner)"
                                    } @else {
                                        "Hosted-runner badge: NO — build-command evidence only"
                                    }
                                }
                            }
                        }
                    }

                    h2 { "1. Status table (color-independent)" }
                    table {
                        thead {
                            tr { th scope="col" { "Check" } th scope="col" { "Status" } th scope="col" { "Evidence" } }
                        }
                        tbody {
                            @for (label, status, detail) in &status_rows {
                                tr {
                                    td { (safe(label)) }
                                    td {
                                        span.status class=(status_class(status)) { (safe(status)) }
                                    }
                                    td { (safe(detail)) }
                                }
                            }
                        }
                    }

                    h2 { "2. Command evidence" }
                    table {
                        thead {
                            tr {
                                th scope="col" { "Role" }
                                th scope="col" { "Command (redacted)" }
                                th scope="col" { "Exit" }
                                th scope="col" { "Duration" }
                                th scope="col" { "Captured environment" }
                                th scope="col" { "Image identifier" }
                                th scope="col" { "Selected diagnostics" }
                                th scope="col" { "Synthetic" }
                                th scope="col" { "Imported" }
                            }
                        }
                        tbody {
                            @for row in &run_rows {
                                tr {
                                    td { (safe(&row.role)) }
                                    td { code { (safe(&row.command)) } }
                                    td { (safe(&row.exit)) }
                                    td { (safe(&row.duration)) }
                                    td { (safe(&row.environment)) }
                                    td { (safe(&row.image)) }
                                    td { (safe(&row.diagnostics)) }
                                    td { (safe(&row.synthetic)) }
                                    td { (safe(&row.imported)) }
                                }
                            }
                        }
                    }
                    p.meta {
                        "Raw build logs are omitted unless the operator runs capture with --raw-logs; raw logs are never embedded in the HTML report."
                    }

                    h2 { "3. Findings" }
                    @if findings.findings.is_empty() {
                        p { "No findings were generated." }
                    }
                    @for f in &findings.findings {
                        article.card class=(if f.patchable { "warn" } else { "fail" }) {
                            h3 { (safe(&f.rule_id)) " — " span.status class=(status_class(f.state.as_str())) { (safe(f.state.as_str())) } }
                            dl.kv {
                                dt { "Affected step" }
                                dd {
                                    (safe(&f.affected_step.workflow_path)) " / " (safe(&f.affected_step.job_id))
                                    " / step " (f.affected_step.step_index) " — " (safe(&f.affected_step.step_name))
                                    @if f.affected_step.job_line_start > 0 {
                                        " (job lines " (f.affected_step.job_line_start) "–" (f.affected_step.job_line_end)
                                        ", build step line " (f.affected_step.build_step_line) ")"
                                    }
                                }
                                dt { "Observed fact" }
                                dd { (safe(&f.observed_fact)) }
                                dt { "Source record pointer" }
                                dd { code { (safe(&f.source_record_pointer)) } }
                                dt { "Candidate dependency" }
                                dd {
                                    @if let Some(dep) = &f.candidate_dependency {
                                        (format!(
                                            "{} (package {}{})",
                                            safe(&dep.tool),
                                            safe(&dep.package),
                                            dep.package_component
                                                .as_deref()
                                                .map(|c| format!(", component {}", safe(c)))
                                                .unwrap_or_default()
                                        ))
                                    } @else {
                                        "none"
                                    }
                                }
                                dt { "Proposed change" }
                                dd { strong { (safe(&f.proposed_change.kind)) } " — " (safe(&f.proposed_change.description)) }
                                dt { "Reason" }
                                dd { (safe(&f.reason)) }
                                dt { "Patchable automatically" }
                                dd { (if f.patchable { "yes" } else { "no" }) }
                            }
                        }
                    }
                    @if !findings.non_findings.is_empty() {
                        h3 { "Non-findings (explicitly not confirmed dependencies)" }
                        table {
                            thead { tr { th scope="col" { "Code" } th scope="col" { "Tool" } th scope="col" { "Note" } } }
                            tbody {
                                @for n in &findings.non_findings {
                                    tr {
                                        td { code { (safe(&n.code)) } }
                                        td { (n.tool.as_deref().map(safe).unwrap_or_else(|| "none".into())) }
                                        td { (safe(&n.note)) }
                                    }
                                }
                            }
                        }
                    }

                    h2 { "4. Proposed patch and setup change" }
                    @if let Some(fix) = candidate_fix {
                        dl.kv {
                            dt { "Mode" }
                            dd { (safe(&fix.mode)) }
                            dt { "Runner label change" }
                            dd { (safe(&fix.source_runner_label)) " → " (safe(&fix.target_runner_label)) }
                            dt { "Packages" }
                            dd { (safe(&fix.packages.join(", "))) }
                            dt { "Tools" }
                            dd { (safe(&fix.tools.join(", "))) }
                            @if !fix.package_source_notes.is_empty() {
                                dt { "Package source notes" }
                                dd {
                                    ul.tight {
                                        @for note in &fix.package_source_notes { li { (safe(note)) } }
                                    }
                                }
                            }
                            @if let Some(p) = &fix.patch {
                                dt { "Patch file" }
                                dd { code { (safe(&p.file_name)) } " · sha256 " code.hash { (safe(&p.sha256)) } @if p.empty { " · empty (already satisfied)" } }
                            }
                            @if let Some(m) = &fix.manual_workflow {
                                dt { "Manual verification workflow" }
                                dd { code { (safe(&m.file_name)) } " · sha256 " code.hash { (safe(&m.sha256)) } " · stored in the report directory, separate from active workflows" }
                            }
                            @if let Some(r) = &fix.image_recipe {
                                dt { "Image recipe fragment" }
                                dd { code { (safe(&r.file_name)) } " · sha256 " code.hash { (safe(&r.sha256)) } }
                            }
                        }
                    } @else {
                        p { "No candidate fix has been generated yet. Run " code { "vestigium propose <migration-dir> --target <label> --out <patch>" } "." }
                    }

                    @if patch_present {
                        h3 { "Patch (line-numbered)" }
                        @if patch_lines.is_empty() {
                            p { "The candidate patch is empty: no workflow change is required." }
                        } @else {
                            pre.numbered {
                                @for (i, line) in patch_lines.iter().enumerate() {
                                    span class=(if line.starts_with('+') && !line.starts_with("+++") { "add" } else if line.starts_with('-') && !line.starts_with("---") { "del" } else { "ctx" }) {
                                        span.ln { (i + 1) }
                                        (safe(line))
                                        "\n"
                                    }
                                }
                            }
                        }
                    }
                    @if !recipe_lines.is_empty() {
                        h3 { "Managed image recipe fragment (reviewed, not applied)" }
                        pre.numbered {
                            @for (i, line) in recipe_lines.iter().enumerate() {
                                span.ctx {
                                    span.ln { (i + 1) }
                                    (safe(line))
                                    "\n"
                                }
                            }
                        }
                    }

                    h2 { "5. Output comparison" }
                    @if rows_out.is_empty() {
                        p { "No declared output files were recorded for comparison." }
                    } @else {
                        table {
                            thead {
                                tr {
                                    th scope="col" { "File" }
                                    th scope="col" { "Source sha256" }
                                    th scope="col" { "Target sha256" }
                                    th scope="col" { "Repaired sha256" }
                                    th scope="col" { "Status" }
                                }
                            }
                            tbody {
                                @for row in &rows_out {
                                    tr {
                                        td { code { (safe(&row.path)) } }
                                        td { code.hash { (safe(&row.source)) } }
                                        td { code.hash { (safe(&row.target)) } }
                                        td { code.hash { (safe(&row.repaired)) } }
                                        td { span.status class=(status_class(&row.status)) { (safe(&row.status)) } }
                                    }
                                }
                            }
                        }
                    }
                    @if exclusions.is_empty() {
                        p.meta { "Named output exclusions: none — exact checksums are required." }
                    } @else {
                        div {
                            strong { "Named output exclusions:" }
                            ul.tight {
                                @for e in &exclusions { li { (safe(e)) } }
                            }
                        }
                    }

                    h2 { "6. Verification" }
                    @if let Some(v) = &manifest.verification {
                        p {
                            strong { "Result: " }
                            span.status class=(if v.verified { "pass" } else { "fail" }) { (if v.verified { "VERIFIED" } else { "FAILED" }) }
                            " · level: " (safe(&v.verification_level))
                            " · hosted-runner badge: " (if v.actual_hosted_runner_badge { "YES" } else { "NO" })
                            " · workflow verification: " (safe(&v.workflow_verification))
                            @if v.bundle_only { " · bundle success only (several fixes changed together)" }
                        }
                        table {
                            thead { tr { th scope="col" { "Verification check" } th scope="col" { "Status" } th scope="col" { "Detail" } } }
                            tbody {
                                @for c in &v.checks {
                                    tr {
                                        td { code { (safe(&c.id)) } }
                                        td { span.status class=(if c.status == "pass" { "pass" } else { "fail" }) { (c.status.to_ascii_uppercase()) } }
                                        td { (safe(&c.detail)) }
                                    }
                                }
                            }
                        }
                        @if !v.setup_delta.is_empty() {
                            h3 { "Recorded setup delta tied to candidate patch" }
                            table {
                                thead { tr { th scope="col" { "Tool" } th scope="col" { "Package" } th scope="col" { "Target resolved" } th scope="col" { "Repaired resolved" } th scope="col" { "Target pkg" } th scope="col" { "Repaired pkg" } } }
                                tbody {
                                    @for d in &v.setup_delta {
                                        tr {
                                            td { code { (safe(&d.tool)) } }
                                            td { code { (safe(&d.package)) } }
                                            td { (if d.target_resolved { "yes" } else { "no" }) }
                                            td { (if d.repaired_resolved { "yes" } else { "no" }) }
                                            td { (d.target_package_installed.map(|b| if b { "installed" } else { "not installed" }).unwrap_or("unknown")) }
                                            td { (d.repaired_package_installed.map(|b| if b { "installed" } else { "not installed" }).unwrap_or("unknown")) }
                                        }
                                    }
                                }
                            }
                            p.meta { "Patch sha256: " code.hash { (safe(&v.setup_delta[0].candidate_patch_sha256)) } }
                        }
                    } @else {
                        p { "Verification has not been run. " code { "vestigium verify" } " requires source pass, target failure consistent with a rule, repaired pass, equal build inputs/command/image, non-empty equivalent outputs, and a setup delta for the patch." }
                    }

                    h2 { "7. Unknowns and visible gaps" }
                    @if unknowns.is_empty() {
                        p { "No unknown fields were reported by the records." }
                    } @else {
                        ul.tight {
                            @for u in &unknowns { li { (safe(u)) } }
                        }
                    }
                    p.meta {
                        "Evidence origins are stored per field in each run record; the report never treats imported evidence as independently authenticated. The HTML report is offline and makes no network requests."
                    }

                    h2 { "8. Copyable local commands" }
                    pre { code { (safe(&rerun_text)) } }
                    p.meta {
                        "A real GitHub Actions run needs separate approval. The manual verification workflow is stored in the report directory under " code { "manual-verify.yml" } " and is not an active workflow."
                    }

                    h2 { "9. Rollback steps" }
                    pre { code { (safe(&rollback_text)) } }
                    p.meta {
                        "Vestigium does not edit your working tree by default and does not run any command from this report."
                    }

                    footer {
                        "Generated by Vestigium 0.1.0 · Offline report · No scripts, external fonts, images or network requests."
                    }
                }
            }
        }
    };
    html.into_string()
}

/// Write a report directory using a staging directory and atomic finalization.
/// If `out_dir` already exists:
/// - an empty directory is replaced atomically;
/// - a Vestigium report is updated file-by-file (manifest last) while
///   preserving unrelated user files;
/// - a non-Vestigium non-empty directory is refused.
pub fn write_report_dir(out_dir: &Path, files: &BTreeMap<String, Vec<u8>>) -> AppResult<()> {
    let parent = out_dir
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent).map_err(|e| {
        AppError::internal(format!(
            "cannot create report parent directory {}: {e}",
            parent.display()
        ))
    })?;

    // Validate existing directory before staging.
    let mut old_managed: Vec<String> = Vec::new();
    if out_dir.exists() {
        if !out_dir.is_dir() {
            return Err(AppError::usage(format!(
                "report output '{}' exists and is not a directory.",
                out_dir.display()
            ))
            .with_next("choose a new --out directory"));
        }
        let entries: Vec<_> = fs::read_dir(out_dir)
            .map_err(|e| AppError::internal(format!("cannot read {}: {e}", out_dir.display())))?
            .filter_map(|e| e.ok())
            .collect();
        if !entries.is_empty() {
            let old_manifest = fs::read(out_dir.join("manifest.json"))
                .ok()
                .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
                .filter(|v| {
                    v.get("schema_version")
                        .and_then(|s| s.as_str())
                        .map(|s| s == crate::evidence::SCHEMA_MANIFEST)
                        .unwrap_or(false)
                });
            let Some(old_manifest) = old_manifest else {
                return Err(AppError::usage(format!(
                    "report output '{}' exists and is not an empty directory or a Vestigium report; refusing to overwrite existing user files.",
                    out_dir.display()
                ))
                .with_next("choose a new empty --out directory"));
            };
            if let Some(map) = old_manifest
                .get("content_hashes")
                .and_then(|v| v.as_object())
            {
                for key in map.keys() {
                    if !key.is_empty()
                        && !key.contains('/')
                        && !key.contains('\\')
                        && key != "."
                        && key != ".."
                        && key != "manifest.json"
                    {
                        old_managed.push(key.clone());
                    }
                }
            }
        }
    }

    // Stage all bytes first.
    let staging = tempfile::Builder::new()
        .prefix(".vestigium-report-stage-")
        .tempdir_in(parent)
        .map_err(|e| {
            AppError::internal(format!(
                "cannot create staging directory in {}: {e}",
                parent.display()
            ))
        })?;
    let staged_dir = staging.path();
    for (name, bytes) in files {
        let path = staged_dir.join(name);
        if let Some(p) = path.parent() {
            fs::create_dir_all(p).map_err(|e| {
                AppError::internal(format!("cannot create staging subdirectory: {e}"))
            })?;
        }
        fs::write(&path, bytes).map_err(|e| {
            AppError::internal(format!("cannot write staged report file {name}: {e}"))
        })?;
    }

    let exists_nonempty = out_dir.exists()
        && fs::read_dir(out_dir)
            .map(|mut r| r.next().is_some())
            .unwrap_or(false);

    if !out_dir.exists() || !exists_nonempty {
        if out_dir.exists() {
            fs::remove_dir(out_dir).map_err(|e| {
                AppError::internal(format!("cannot replace empty report directory: {e}"))
            })?;
        }
        let staged_path = staging.keep();
        fs::rename(&staged_path, out_dir).map_err(|e| {
            let _ = fs::remove_dir_all(&staged_path);
            AppError::internal(format!(
                "cannot atomically finalize report directory {}: {e}",
                out_dir.display()
            ))
        })?;
        return Ok(());
    }

    // Existing Vestigium report: update managed files atomically, manifest last.
    for (name, bytes) in files {
        if name == "manifest.json" {
            continue;
        }
        atomic_write(&out_dir.join(name), bytes)?;
    }
    if let Some(bytes) = files.get("manifest.json") {
        atomic_write(&out_dir.join("manifest.json"), bytes)?;
    }

    // Remove stale files that were managed by the previous Vestigium manifest
    // but are no longer active. Unrelated user files are never in old_managed
    // and are therefore preserved.
    let new_managed: std::collections::BTreeSet<String> = files
        .get("manifest.json")
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(b).ok())
        .and_then(|v| v.get("content_hashes").and_then(|m| m.as_object()).cloned())
        .map(|m| m.keys().cloned().collect())
        .unwrap_or_default();
    for name in old_managed {
        if !new_managed.contains(&name) && !files.contains_key(&name) {
            let _ = fs::remove_file(out_dir.join(&name));
        }
    }
    Ok(())
}

/// Write a single candidate patch atomically.
pub fn write_patch_file(path: &Path, bytes: &[u8]) -> AppResult<()> {
    atomic_write(path, bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn css_has_print_layout_and_no_external_urls() {
        assert!(CSS.contains("@media print"));
        assert!(!CSS.contains("http://"));
        assert!(!CSS.contains("https://"));
        assert!(!CSS.contains("url("));
    }

    #[test]
    fn status_class_is_text_based_not_color_only() {
        assert_eq!(status_class("PASS"), "pass");
        assert_eq!(status_class("FAIL"), "fail");
        assert_eq!(status_class("EQUAL"), "pass");
        assert_eq!(status_class("DIFFERS"), "fail");
        assert_eq!(status_class("NOT RUN"), "unknown");
    }

    #[test]
    fn preserving_user_files_in_existing_report_dir() {
        let dir = tempfile::tempdir().unwrap();
        let report = dir.path().join("report");
        fs::create_dir_all(&report).unwrap();
        fs::write(report.join("my-notes.txt"), "keep me").unwrap();
        // Not a Vestigium report yet, so writing must be refused.
        let mut files = BTreeMap::new();
        files.insert("manifest.json".to_string(), b"{}".to_vec());
        let err = write_report_dir(&report, &files).unwrap_err();
        assert_eq!(err.code, 2);
        assert_eq!(
            fs::read_to_string(report.join("my-notes.txt")).unwrap(),
            "keep me"
        );
    }

    #[test]
    fn stale_managed_file_is_removed_but_user_file_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let report = dir.path().join("report");
        let mut old_manifest = serde_json::json!({
            "schema_version": "vestigium.manifest.v1",
            "content_hashes": {"findings.json": "old", "image-recipe.sh": "old"}
        });
        let mut first = BTreeMap::new();
        first.insert(
            "manifest.json".to_string(),
            serde_json::to_vec(&old_manifest).unwrap(),
        );
        first.insert("image-recipe.sh".to_string(), b"old recipe".to_vec());
        write_report_dir(&report, &first).unwrap();
        fs::write(report.join("user.txt"), "keep").unwrap();

        old_manifest = serde_json::json!({
            "schema_version": "vestigium.manifest.v1",
            "content_hashes": {"findings.json": "new"}
        });
        let mut second = BTreeMap::new();
        second.insert(
            "manifest.json".to_string(),
            serde_json::to_vec(&old_manifest).unwrap(),
        );
        second.insert("findings.json".to_string(), b"new".to_vec());
        write_report_dir(&report, &second).unwrap();
        assert!(!report.join("image-recipe.sh").exists());
        assert_eq!(fs::read_to_string(report.join("user.txt")).unwrap(), "keep");
        assert_eq!(fs::read(report.join("findings.json")).unwrap(), b"new");
    }

    #[test]
    fn vestigium_report_dir_is_updated_and_user_file_kept() {
        let dir = tempfile::tempdir().unwrap();
        let report = dir.path().join("report");
        let mut first = BTreeMap::new();
        first.insert(
            "manifest.json".to_string(),
            br#"{"schema_version":"vestigium.manifest.v1"}"#.to_vec(),
        );
        first.insert("findings.json".to_string(), b"old".to_vec());
        write_report_dir(&report, &first).unwrap();
        fs::write(report.join("notes.txt"), "mine").unwrap();
        let mut second = BTreeMap::new();
        second.insert(
            "manifest.json".to_string(),
            br#"{"schema_version":"vestigium.manifest.v1"}"#.to_vec(),
        );
        second.insert("findings.json".to_string(), b"new".to_vec());
        write_report_dir(&report, &second).unwrap();
        assert_eq!(fs::read(report.join("findings.json")).unwrap(), b"new");
        assert_eq!(
            fs::read_to_string(report.join("notes.txt")).unwrap(),
            "mine"
        );
    }
}
