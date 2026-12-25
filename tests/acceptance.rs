mod common;

use common::*;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

struct MigrationPaths {
    with_rsync: PathBuf,
    old: PathBuf,
    new: PathBuf,
    migration: PathBuf,
    patch: PathBuf,
    repaired: PathBuf,
    final_dir: PathBuf,
}

fn init_repo(repo: &Path) {
    let o = run_in(
        repo,
        &[
            "init",
            "--workflow",
            ".github/workflows/pages.yml",
            "--job",
            "deploy",
            "--step",
            "4",
            "--output-dir",
            "site/dist",
        ],
    );
    assert_ok(&o, "init");
    let text = String::from_utf8_lossy(&o.stdout);
    assert!(text.contains("Build site"), "{text}");
    assert!(text.contains("bash site/build.sh"), "{text}");
}

fn capture(
    repo: &Path,
    bin_dir: &Path,
    role: &str,
    out: &Path,
    extra_env: &[(&str, &str)],
    command: &[&str],
) -> std::process::Output {
    let out_s = out.to_string_lossy().into_owned();
    let args = ["capture", "--role", role, "--out", out_s.as_str()];
    run_in_path(repo, bin_dir, extra_env, &args, command)
}

fn setup_migration(repo: &Path, root: &Path, with_dpkg: bool) -> MigrationPaths {
    make_repo(repo);
    let with_rsync = make_bin_dir(root, "bin with rsync", true, with_dpkg);
    let without_rsync = make_bin_dir(root, "bin without rsync", false, with_dpkg);
    init_repo(repo);

    let out_dir = root.join("records with spaces");
    fs::create_dir_all(&out_dir).unwrap();
    let old = out_dir.join("old record.json");
    let new = out_dir.join("new record.json");
    let migration = out_dir.join("migration report");
    let patch = out_dir.join("candidate patch.patch");
    let repaired = out_dir.join("fixed record.json");
    let final_dir = out_dir.join("final report");

    let src = capture(
        repo,
        &with_rsync,
        "source",
        &old,
        &[],
        &["bash", "site/build.sh"],
    );
    assert_ok(&src, "source capture");
    let tgt = capture(
        repo,
        &without_rsync,
        "target",
        &new,
        &[],
        &["bash", "site/build.sh"],
    );
    assert_eq!(
        tgt.status.code(),
        Some(127),
        "target should fail with command-not-found: stdout={} stderr={}",
        stdout(&tgt),
        stderr(&tgt)
    );

    let old_s = old.to_string_lossy().into_owned();
    let new_s = new.to_string_lossy().into_owned();
    let mig_s = migration.to_string_lossy().into_owned();
    let cmp = run_in(repo, &["compare", &old_s, &new_s, "--out", &mig_s]);
    assert_ok(&cmp, "compare");

    MigrationPaths {
        with_rsync,
        old,
        new,
        migration,
        patch,
        repaired,
        final_dir,
    }
}

fn propose(repo: &Path, paths: &MigrationPaths, extra: &[&str]) -> std::process::Output {
    let mig_s = paths.migration.to_string_lossy().into_owned();
    let patch_s = paths.patch.to_string_lossy().into_owned();
    let mut args: Vec<&str> = vec![
        "propose",
        &mig_s,
        "--target",
        "ubuntu-26.04",
        "--out",
        &patch_s,
    ];
    args.extend_from_slice(extra);
    run_in(repo, &args)
}

#[test]
fn happy_path_capture_compare_propose_verify_with_real_rsync_emulation() {
    let root = temp_root("vestigium happy");
    let repo = root.path().join("repo with spaces");
    let paths = setup_migration(&repo, root.path(), false);

    // Source/target records contain no raw log by default.
    let old_json = read_json(&paths.old);
    let new_json = read_json(&paths.new);
    assert_eq!(old_json["role"], "source");
    assert_eq!(new_json["role"], "target");
    assert_eq!(new_json["child"]["exit_code"], 127);
    assert_eq!(new_json["raw_logs"]["included"], false);
    assert!(!PathBuf::from(format!("{}.raw.log", paths.new.display())).exists());
    assert_eq!(new_json["environment"]["runner_kind"], "emulated");
    assert_eq!(new_json["synthetic"], true);
    assert_eq!(old_json["command"]["display"], "bash site/build.sh");
    let target_rsync = new_json["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["tool"] == "rsync")
        .unwrap();
    assert_eq!(target_rsync["resolved"], false);
    assert_eq!(target_rsync["package_installed"], serde_json::Value::Null);
    assert!(target_rsync["diagnostic_codes"]
        .as_array()
        .unwrap()
        .iter()
        .any(|c| c == "UNKNOWN_PACKAGE_OWNER"));

    // Findings: exactly one suspected patchable dependency on rsync.
    let findings = read_json(&paths.migration.join("findings.json"));
    let list = findings["findings"].as_array().unwrap();
    assert_eq!(list.len(), 1, "findings: {findings}");
    assert_eq!(list[0]["rule_id"], "RM-MISSING-EXECUTABLE");
    assert_eq!(list[0]["state"], "suspected");
    assert_eq!(list[0]["patchable"], true);
    assert_eq!(list[0]["candidate_dependency"]["tool"], "rsync");
    assert_eq!(list[0]["candidate_dependency"]["package"], "rsync");
    assert!(list[0]["observed_fact"]
        .as_str()
        .unwrap()
        .contains("did not resolve"));
    let non_findings = findings["non_findings"].as_array().unwrap();
    assert!(non_findings.iter().any(|n| n["tool"] == "jq"));
    assert!(non_findings.iter().any(|n| n["tool"] == "python3"));

    // Propose writes only the patch/report, never the user's workflow.
    let workflow_before = fs::read(repo.join(".github/workflows/pages.yml")).unwrap();
    let prop = propose(&repo, &paths, &[]);
    assert_ok(&prop, "propose");
    assert_eq!(
        fs::read(repo.join(".github/workflows/pages.yml")).unwrap(),
        workflow_before,
        "propose must not edit the working tree workflow"
    );
    let patch_text = fs::read_to_string(&paths.patch).unwrap();
    assert!(patch_text.contains("-    runs-on: ubuntu-22.04"));
    assert!(patch_text.contains("+    runs-on: ubuntu-26.04"));
    assert!(patch_text.contains("+      - name: Ensure rsync is available"));
    assert!(patch_text.contains("+          sudo apt-get install -y --no-install-recommends rsync"));
    assert!(paths.migration.join("manual-verify.yml").exists());
    let manual = fs::read_to_string(paths.migration.join("manual-verify.yml")).unwrap();
    assert!(manual.contains("permissions:\n  contents: read"));
    assert!(manual.contains("workflow_dispatch"));
    assert!(!manual.contains("pages: write"));
    assert!(!manual.contains("secrets."));
    assert!(manual.contains("persist-credentials: false"));

    // Repaired target: same build command, rsync restored.
    let rep = capture(
        &repo,
        &paths.with_rsync,
        "repaired",
        &paths.repaired,
        &[],
        &["bash", "site/build.sh"],
    );
    assert_ok(&rep, "repaired capture");
    let rep_json = read_json(&paths.repaired);
    assert_eq!(rep_json["child"]["exit_code"], 0);
    assert_eq!(rep_json["declared_outputs"][0]["file_count"], 2);

    // Verify succeeds at build-command level, never hosted-runner.
    let mig_s = paths.migration.to_string_lossy().into_owned();
    let rep_s = paths.repaired.to_string_lossy().into_owned();
    let patch_s = paths.patch.to_string_lossy().into_owned();
    let fin_s = paths.final_dir.to_string_lossy().into_owned();
    let ver = run_in(
        &repo,
        &[
            "verify", &mig_s, &rep_s, "--patch", &patch_s, "--out", &fin_s,
        ],
    );
    assert_ok(&ver, "verify");
    let ver_out = stdout(&ver);
    assert!(ver_out.contains("Verification: PASS"), "{ver_out}");
    assert!(
        ver_out.contains("Verification level: build-command"),
        "{ver_out}"
    );
    assert!(ver_out.contains("Hosted-runner badge: NO"), "{ver_out}");

    let final_manifest = read_json(&paths.final_dir.join("manifest.json"));
    assert_eq!(final_manifest["schema_version"], "vestigium.manifest.v1");
    assert_eq!(final_manifest["kind"], "verification");
    assert_eq!(final_manifest["verdict"], "verified");
    assert_eq!(final_manifest["verification_level"], "build-command");
    assert_eq!(final_manifest["actual_hosted_runner_badge"], false);
    assert_eq!(final_manifest["workflow_verification"], "not-performed");
    let verification = &final_manifest["verification"];
    assert_eq!(verification["verified"], true);
    assert_eq!(verification["bundle_only"], false);
    assert!(verification["checks"]
        .as_array()
        .unwrap()
        .iter()
        .all(|c| c["status"] == "pass"));
    let delta = &verification["setup_delta"][0];
    assert_eq!(delta["tool"], "rsync");
    assert_eq!(delta["target_resolved"], false);
    assert_eq!(delta["repaired_resolved"], true);
    assert_eq!(delta["candidate_patch_sha256"], sha_of(&paths.patch));

    let final_findings = read_json(&paths.final_dir.join("findings.json"));
    assert_eq!(
        final_findings["findings"][0]["state"],
        "confirmed-on-target"
    );
    assert_eq!(
        final_findings["candidate_fix"]["mode"],
        "workflow-setup-step"
    );

    // Output comparison uses exact checksums for both source and repaired.
    let src_files = old_json["declared_outputs"][0]["files"].as_array().unwrap();
    let rep_files = rep_json["declared_outputs"][0]["files"].as_array().unwrap();
    assert_eq!(src_files.len(), 2);
    assert_eq!(src_files, rep_files);
    assert!(src_files.iter().any(|f| f["path"] == "index.html"));
    assert!(src_files.iter().any(|f| f["path"] == "app.css"));

    // Offline + escaped + no leaks in the final report.
    let html = fs::read_to_string(paths.final_dir.join("report.html")).unwrap();
    assert!(html.contains("SYNTHETIC DATA"));
    assert!(html.contains("ubuntu-26.04"));
    assert!(html.contains("build-command evidence"));
    assert!(html.contains("@media print"));
    assert!(html.contains("Rollback steps"));
    assert!(html.contains("Named output exclusions: none"));
    assert!(!html.contains("<script"));
    assert!(!html.contains("http://"));
    assert!(!html.contains("https://"));
    assert!(!html.contains("src="));
    assert!(!html.contains("url("));
    assert!(!html.contains(root.path().to_string_lossy().as_ref()));
    assert!(!html.contains("/home/shiva"));
    assert!(!html.contains("ghp_"));
    assert!(paths.final_dir.join("candidate.patch").exists());
    assert!(paths.final_dir.join("manual-verify.yml").exists());

    // Output written to a fresh directory with spaces worked end to end.
    assert!(paths.final_dir.to_string_lossy().contains(' '));
}

fn sha_of(path: &Path) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(fs::read(path).unwrap());
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

#[test]
fn second_proposal_against_patched_workflow_is_empty() {
    let root = temp_root("vestigium second");
    let repo = root.path().join("repo with spaces");
    let paths = setup_migration(&repo, root.path(), false);
    let prop = propose(&repo, &paths, &[]);
    assert_ok(&prop, "first propose");

    let repo2 = root.path().join("patched copy");
    make_repo(&repo2);
    let patch_s = paths.patch.to_string_lossy().into_owned();
    let out = Command::new("git")
        .args(["apply", &patch_s])
        .current_dir(&repo2)
        .output()
        .unwrap();
    assert!(out.status.success(), "git apply failed: {}", stderr(&out));

    let second = root.path().join("second.patch");
    let mig_s = paths.migration.to_string_lossy().into_owned();
    let second_s = second.to_string_lossy().into_owned();
    let o = run_in(
        &repo2,
        &[
            "propose",
            &mig_s,
            "--target",
            "ubuntu-26.04",
            "--out",
            &second_s,
        ],
    );
    assert_ok(&o, "second propose");
    assert!(stdout(&o).contains("Proposal is empty"));
    assert_eq!(fs::metadata(&second).unwrap().len(), 0);
}

#[test]
fn path_differs_while_package_installed_explains_resolution_and_refuses_patch() {
    let root = temp_root("vestigium path");
    let repo = root.path().join("repo with spaces");
    let paths = setup_migration(&repo, root.path(), true);

    let new_json = read_json(&paths.new);
    let rsync = new_json["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["tool"] == "rsync")
        .unwrap();
    assert_eq!(rsync["resolved"], false);
    assert_eq!(rsync["package_installed"], true);
    assert_eq!(rsync["path_mismatch"], true);
    assert_eq!(rsync["binary_off_path"], true);
    assert!(rsync["diagnostic_codes"]
        .as_array()
        .unwrap()
        .iter()
        .any(|c| c == "PATH_MISMATCH"));

    let findings = read_json(&paths.migration.join("findings.json"));
    let f = &findings["findings"][0];
    assert_eq!(f["rule_id"], "RM-PATH-MISMATCH");
    assert_eq!(f["state"], "observed");
    assert_eq!(f["patchable"], false);
    assert!(f["observed_fact"].as_str().unwrap().contains("installed"));
    assert!(f["reason"].as_str().unwrap().contains("PATH"));
    assert!(findings["findings"]
        .as_array()
        .unwrap()
        .iter()
        .all(|f| f["rule_id"] != "RM-MISSING-EXECUTABLE"));

    let prop = propose(&repo, &paths, &[]);
    assert_eq!(
        prop.status.code(),
        Some(3),
        "propose must refuse: {}",
        stderr(&prop)
    );
    assert!(
        !paths.patch.exists(),
        "no unsafe package patch should be generated"
    );
    assert!(stderr(&prop).contains("cannot be auto-patched"));
}

#[test]
fn build_exits_zero_but_different_output_is_output_mismatch() {
    let root = temp_root("vestigium outputdiff");
    let repo = root.path().join("repo with spaces");
    make_repo(&repo);
    fs::create_dir_all(repo.join("site/alt-src")).unwrap();
    fs::write(
        repo.join("site/alt-src/index.html"),
        "<h1>a different site</h1>\n",
    )
    .unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-qm", "add alternate source"]);
    init_repo(&repo);

    let with_rsync = make_bin_dir(root.path(), "bin with rsync", true, false);
    let old = root.path().join("old.json");
    let new = root.path().join("new.json");
    let migration = root.path().join("migration");
    let patch = root.path().join("candidate.patch");

    assert_ok(
        &capture(
            &repo,
            &with_rsync,
            "source",
            &old,
            &[],
            &["bash", "site/build.sh"],
        ),
        "source capture",
    );
    assert_ok(
        &capture(
            &repo,
            &with_rsync,
            "target",
            &new,
            &[("VESTIGIUM_SITE_SRC", "site/alt-src")],
            &["bash", "site/build.sh"],
        ),
        "target capture (exits 0 with different output)",
    );
    let new_json = read_json(&new);
    assert_eq!(new_json["child"]["exit_code"], 0);

    let old_s = old.to_string_lossy().into_owned();
    let new_s = new.to_string_lossy().into_owned();
    let mig_s = migration.to_string_lossy().into_owned();
    let cmp = run_in(&repo, &["compare", &old_s, &new_s, "--out", &mig_s]);
    assert_ok(&cmp, "compare exit 0 with output mismatch finding");

    let findings = read_json(&migration.join("findings.json"));
    let f = &findings["findings"][0];
    assert_eq!(f["rule_id"], "RM-OUTPUT-MISMATCH");
    assert_eq!(f["state"], "observed");
    assert_eq!(f["patchable"], false);
    assert!(f["observed_fact"]
        .as_str()
        .unwrap()
        .contains("sha256 differs"));

    let patch_s = patch.to_string_lossy().into_owned();
    let prop = run_in(
        &repo,
        &[
            "propose",
            &mig_s,
            "--target",
            "ubuntu-26.04",
            "--out",
            &patch_s,
        ],
    );
    assert_eq!(prop.status.code(), Some(3));
    assert!(!patch.exists());
}

#[test]
fn empty_output_repair_is_rejected_even_when_build_exits_zero() {
    let root = temp_root("vestigium empty");
    let repo = root.path().join("repo with spaces");
    let paths = setup_migration(&repo, root.path(), false);
    assert_ok(&propose(&repo, &paths, &[]), "propose");

    // An empty, untracked source dir: build inputs are unchanged, command is
    // unchanged, rsync succeeds, and it deletes site/dist to zero files.
    fs::create_dir_all(repo.join("site/empty-src")).unwrap();
    let rep = capture(
        &repo,
        &paths.with_rsync,
        "repaired",
        &paths.repaired,
        &[("VESTIGIUM_SITE_SRC", "site/empty-src")],
        &["bash", "site/build.sh"],
    );
    assert_ok(&rep, "empty-output repaired capture exits 0");
    let rep_json = read_json(&paths.repaired);
    assert_eq!(rep_json["child"]["exit_code"], 0);
    assert_eq!(rep_json["declared_outputs"][0]["file_count"], 0);

    let mig_s = paths.migration.to_string_lossy().into_owned();
    let rep_s = paths.repaired.to_string_lossy().into_owned();
    let patch_s = paths.patch.to_string_lossy().into_owned();
    let fin_s = paths.final_dir.to_string_lossy().into_owned();
    let ver = run_in(
        &repo,
        &[
            "verify", &mig_s, &rep_s, "--patch", &patch_s, "--out", &fin_s,
        ],
    );
    assert_eq!(
        ver.status.code(),
        Some(4),
        "stdout={} stderr={}",
        stdout(&ver),
        stderr(&ver)
    );
    let manifest = read_json(&paths.final_dir.join("manifest.json"));
    assert_eq!(manifest["verification"]["verified"], false);
    assert_eq!(manifest["verdict"], "verification-failed");
    let checks = manifest["verification"]["checks"].as_array().unwrap();
    let empty_check = checks
        .iter()
        .find(|c| c["id"] == "declared_outputs_present")
        .unwrap();
    assert_eq!(empty_check["status"], "fail");
    assert!(empty_check["detail"].as_str().unwrap().contains("empty"));
    let eq_check = checks
        .iter()
        .find(|c| c["id"] == "outputs_equivalent")
        .unwrap();
    assert_eq!(eq_check["status"], "fail");
    // Not confirmed.
    let findings = read_json(&paths.final_dir.join("findings.json"));
    assert_eq!(findings["findings"][0]["state"], "suspected");
    let html = fs::read_to_string(paths.final_dir.join("report.html")).unwrap();
    assert!(html.contains("FAILED"));
    assert!(html.contains("empty"));
}

#[test]
fn dirty_revision_and_changed_command_are_refused_by_verify() {
    let root = temp_root("vestigium dirty");
    let repo = root.path().join("repo with spaces");
    let paths = setup_migration(&repo, root.path(), false);
    assert_ok(&propose(&repo, &paths, &[]), "propose");

    // Repaired capture with a dirty tracked file.
    fs::write(
        repo.join("site/src/index.html"),
        format!("{}\n<!-- dirty -->\n", SAMPLE_INDEX),
    )
    .unwrap();
    let dirty_rep = capture(
        &repo,
        &paths.with_rsync,
        "repaired",
        &paths.repaired,
        &[],
        &["bash", "site/build.sh"],
    );
    assert_ok(&dirty_rep, "dirty repaired capture still runs");
    let dirty_json = read_json(&paths.repaired);
    assert_eq!(
        dirty_json["repository"]["tracked_changes"]["status"],
        "dirty"
    );

    let mig_s = paths.migration.to_string_lossy().into_owned();
    let rep_s = paths.repaired.to_string_lossy().into_owned();
    let patch_s = paths.patch.to_string_lossy().into_owned();
    let fin_s = paths.final_dir.to_string_lossy().into_owned();
    let ver = run_in(
        &repo,
        &[
            "verify", &mig_s, &rep_s, "--patch", &patch_s, "--out", &fin_s,
        ],
    );
    assert_eq!(ver.status.code(), Some(4));
    let manifest = read_json(&paths.final_dir.join("manifest.json"));
    let checks = manifest["verification"]["checks"].as_array().unwrap();
    let clean = checks
        .iter()
        .find(|c| c["id"] == "clean_revisions")
        .unwrap();
    assert_eq!(clean["status"], "fail");

    // Restore the repo and recapture with a different command.
    git(&repo, &["checkout", "--", "site/src/index.html"]);
    let changed = capture(
        &repo,
        &paths.with_rsync,
        "repaired",
        &paths.repaired,
        &[],
        &["bash", "site/build.sh", "extra-arg"],
    );
    assert_ok(&changed, "changed-command repaired capture");
    let final2 = root.path().join("final2");
    let fin2_s = final2.to_string_lossy().into_owned();
    let ver2 = run_in(
        &repo,
        &[
            "verify", &mig_s, &rep_s, "--patch", &patch_s, "--out", &fin2_s,
        ],
    );
    assert_eq!(ver2.status.code(), Some(4));
    let manifest2 = read_json(&final2.join("manifest.json"));
    let checks2 = manifest2["verification"]["checks"].as_array().unwrap();
    let same_cmd = checks2.iter().find(|c| c["id"] == "same_command").unwrap();
    assert_eq!(same_cmd["status"], "fail");
}

#[test]
fn stale_or_tampered_patch_is_rejected() {
    let root = temp_root("vestigium stale");
    let repo = root.path().join("repo with spaces");
    let paths = setup_migration(&repo, root.path(), false);
    assert_ok(&propose(&repo, &paths, &[]), "propose");
    let rep = capture(
        &repo,
        &paths.with_rsync,
        "repaired",
        &paths.repaired,
        &[],
        &["bash", "site/build.sh"],
    );
    assert_ok(&rep, "repaired capture");

    let stale = root.path().join("stale.patch");
    let mut bytes = fs::read(&paths.patch).unwrap();
    bytes.extend_from_slice(b"\n# stale edit\n");
    fs::write(&stale, bytes).unwrap();

    let mig_s = paths.migration.to_string_lossy().into_owned();
    let rep_s = paths.repaired.to_string_lossy().into_owned();
    let stale_s = stale.to_string_lossy().into_owned();
    let fin_s = paths.final_dir.to_string_lossy().into_owned();
    let ver = run_in(
        &repo,
        &[
            "verify", &mig_s, &rep_s, "--patch", &stale_s, "--out", &fin_s,
        ],
    );
    assert_eq!(ver.status.code(), Some(4));
    let manifest = read_json(&paths.final_dir.join("manifest.json"));
    let checks = manifest["verification"]["checks"].as_array().unwrap();
    let patch_check = checks
        .iter()
        .find(|c| c["id"] == "candidate_patch_integrity")
        .unwrap();
    assert_eq!(patch_check["status"], "fail");
    assert!(patch_check["detail"]
        .as_str()
        .unwrap()
        .contains("stale or mixed-up patch"));
}

#[test]
fn cancelled_child_terminates_and_is_recorded_as_cancelled() {
    let root = temp_root("vestigium cancel");
    let repo = root.path().join("repo with spaces");
    make_repo(&repo);
    let out = root.path().join("cancel record.json");
    let out_s = out.to_string_lossy().into_owned();

    let mut child = Command::new(bin())
        .current_dir(&repo)
        .args([
            "capture",
            "--role",
            "target",
            "--out",
            &out_s,
            "--",
            "/bin/sleep",
            "30",
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    std::thread::sleep(Duration::from_millis(300));
    unsafe {
        libc::kill(child.id() as i32, libc::SIGTERM);
    }
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if start.elapsed() > Duration::from_secs(8) {
            let _ = child.kill();
            panic!("capture did not exit promptly after SIGTERM");
        }
        std::thread::sleep(Duration::from_millis(25));
    };
    assert_eq!(status.code(), Some(143));
    let record = read_json(&out);
    assert_eq!(record["child"]["cancelled"], true);
    assert_eq!(record["child"]["exit_code"], serde_json::Value::Null);
    assert_eq!(record["child"]["signal"], 15);
    assert!(record["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"] == "CANCELLED"));
    assert!(record["duration_ms"].as_u64().unwrap() < 5000);
}

#[test]
fn capture_redacts_command_arguments_and_raw_logs_are_opt_in() {
    let root = temp_root("vestigium redact");
    let repo = root.path().join("repo with spaces");
    make_repo(&repo);
    let out = root.path().join("redacted.json");
    let out_s = out.to_string_lossy().into_owned();

    let o = run_in(
        &repo,
        &[
            "capture",
            "--role",
            "source",
            "--out",
            &out_s,
            "--",
            "/bin/echo",
            "TOKEN=ghp_FAKE_SECRET_123",
            "/home/shiva/private/file",
            "https://private.example/repo",
            "ghp_SECOND_FAKE",
        ],
    );
    assert_ok(&o, "redacted capture");
    let text = fs::read_to_string(&out).unwrap();
    for forbidden in [
        "ghp_FAKE_SECRET_123",
        "ghp_SECOND_FAKE",
        "/home/shiva",
        "private.example",
    ] {
        assert!(!text.contains(forbidden), "record leaked {forbidden}");
    }
    let value: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(
        value["command"]["redacted_argv"],
        serde_json::json!([
            "echo",
            "TOKEN=<redacted>",
            "<redacted-path>",
            "<redacted-url>",
            "<redacted>"
        ])
    );
    assert_eq!(value["raw_logs"]["included"], false);
    assert!(!PathBuf::from(format!("{}.raw.log", out.display())).exists());

    // With explicit opt-in the local raw log exists, while the run record still
    // does not embed raw output or unredacted argv.
    let out2 = root.path().join("with raw.json");
    let out2_s = out2.to_string_lossy().into_owned();
    let o2 = run_in(
        &repo,
        &[
            "capture",
            "--role",
            "source",
            "--out",
            &out2_s,
            "--raw-logs",
            "--",
            "/bin/echo",
            "TOKEN=ghp_FAKE_SECRET_123",
        ],
    );
    assert_ok(&o2, "raw log capture");
    let record2 = fs::read_to_string(&out2).unwrap();
    assert!(!record2.contains("ghp_FAKE_SECRET_123"));
    let value2: serde_json::Value = serde_json::from_str(&record2).unwrap();
    assert_eq!(value2["raw_logs"]["included"], true);
    let raw = PathBuf::from(format!("{}.raw.log", out2.display()));
    assert!(raw.exists());
    let raw_text = fs::read_to_string(&raw).unwrap();
    assert!(raw_text.contains("TOKEN=ghp_FAKE_SECRET_123"));
    assert!(!raw_text.contains("/home/shiva"));
}

#[test]
fn cli_usage_and_unsupported_comparisons_use_documented_exit_codes() {
    let root = temp_root("vestigium codes");
    let repo = root.path().join("repo with spaces");
    make_repo(&repo);

    // Missing required arguments => 2.
    let usage = run_in(&repo, &["init"]);
    assert_eq!(usage.status.code(), Some(2));

    // Unsupported matrix workflow => 3.
    fs::write(
        repo.join(".github/workflows/matrix.yml"),
        "jobs:\n  deploy:\n    strategy:\n      matrix:\n        os: [ubuntu-22.04]\n    runs-on: ${{ matrix.os }}\n    steps:\n      - name: Build\n        run: make\n",
    )
    .unwrap();
    let matrix = run_in(
        &repo,
        &[
            "init",
            "--workflow",
            ".github/workflows/matrix.yml",
            "--job",
            "deploy",
            "--step",
            "1",
        ],
    );
    assert_eq!(matrix.status.code(), Some(3));
    assert!(stderr(&matrix).contains("matrix"));

    // Mislabeled target (same role twice) => compare 3.
    let out = root.path().join("source.json");
    let out_s = out.to_string_lossy().into_owned();
    assert_ok(
        &run_in(
            &repo,
            &[
                "capture",
                "--role",
                "source",
                "--out",
                &out_s,
                "--",
                "/bin/true",
            ],
        ),
        "capture true",
    );
    let mig = root.path().join("bad migration");
    let mig_s = mig.to_string_lossy().into_owned();
    let cmp = run_in(&repo, &["compare", &out_s, &out_s, "--out", &mig_s]);
    assert_eq!(cmp.status.code(), Some(3));
    assert!(stderr(&cmp).contains("role"));
    assert!(mig.join("report.html").exists());
}

#[test]
fn json_output_is_clean_and_hosted_kind_requires_github_indicators() {
    let root = temp_root("vestigium json");
    let repo = root.path().join("repo with spaces");
    make_repo(&repo);
    let out = root.path().join("json record.json");
    let out_s = out.to_string_lossy().into_owned();

    let mut cmd = Command::new(bin());
    cmd.current_dir(&repo)
        .env_remove("GITHUB_ACTIONS")
        .env_remove("RUNNER_ENVIRONMENT")
        .env_remove("GITHUB_RUN_ID")
        .env_remove("ImageOS")
        .env_remove("ImageVersion")
        .env("VESTIGIUM_RUNNER_KIND", "github-hosted")
        .args([
            "--json",
            "capture",
            "--role",
            "source",
            "--out",
            &out_s,
            "--",
            "/bin/true",
        ]);
    let o = cmd.output().unwrap();
    assert_ok(&o, "json capture");
    let text = stdout(&o);
    assert!(
        !text.contains('\u{1b}'),
        "JSON output must not contain ANSI color"
    );
    let parsed: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(parsed["schema_version"], "vestigium.run.v1");
    // Operator assertion alone is ignored.
    assert_eq!(parsed["environment"]["runner_kind"], "local");
    let gaps = parsed["capture"]["gaps"].to_string();
    assert!(gaps.contains("github-hosted was ignored"), "{gaps}");

    // With GitHub's own hosted-runner indicators, it is classified as hosted.
    let out2 = root.path().join("hosted record.json");
    let out2_s = out2.to_string_lossy().into_owned();
    let mut cmd2 = Command::new(bin());
    cmd2.current_dir(&repo)
        .env("GITHUB_ACTIONS", "true")
        .env("RUNNER_ENVIRONMENT", "github-hosted")
        .env("GITHUB_RUN_ID", "123456")
        .env("ImageOS", "ubuntu24")
        .env("ImageVersion", "20261225.1")
        .env("VESTIGIUM_RUNNER_KIND", "github-hosted")
        .args([
            "--json",
            "capture",
            "--role",
            "source",
            "--out",
            &out2_s,
            "--",
            "/bin/true",
        ]);
    let o2 = cmd2.output().unwrap();
    assert_ok(&o2, "hosted json capture");
    let parsed2: serde_json::Value = serde_json::from_str(&stdout(&o2)).unwrap();
    assert_eq!(parsed2["environment"]["runner_kind"], "github-hosted");
    assert_eq!(
        parsed2["environment"]["image_identifier"],
        "ubuntu24-20261225.1"
    );

    // Clap usage errors are exit 2 and JSON error output has no color.
    let bad = run_in(&repo, &["--json", "init"]);
    assert_eq!(bad.status.code(), Some(2));
    assert!(!stdout(&bad).contains('\u{1b}'));
    assert!(!stderr(&bad).contains('\u{1b}'));
}

#[test]
fn failed_capture_write_preserves_existing_output_file() {
    use std::os::unix::fs::PermissionsExt;
    let root = temp_root("vestigium partial");
    let repo = root.path().join("repo with spaces");
    make_repo(&repo);
    let out_dir = root.path().join("read only dir");
    std::fs::create_dir_all(&out_dir).unwrap();
    let out = out_dir.join("old.json");
    std::fs::write(&out, "existing user data").unwrap();
    std::fs::set_permissions(&out_dir, std::fs::Permissions::from_mode(0o555)).unwrap();

    let out_s = out.to_string_lossy().into_owned();
    let result = run_in(
        &repo,
        &[
            "capture",
            "--role",
            "source",
            "--out",
            &out_s,
            "--",
            "/bin/true",
        ],
    );
    // Restore permissions so TempDir cleanup can proceed.
    std::fs::set_permissions(&out_dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(result.status.code(), Some(1), "stderr={}", stderr(&result));
    assert_eq!(
        std::fs::read_to_string(&out).unwrap(),
        "existing user data",
        "a failed atomic write must not truncate the previous output"
    );
    assert!(stderr(&result).contains("error:"));
}

#[test]
fn image_prerequisite_mode_only_changes_label_and_emits_reviewed_recipe() {
    let root = temp_root("vestigium image mode");
    let repo = root.path().join("repo with spaces");
    let paths = setup_migration(&repo, root.path(), false);

    let prop = propose(&repo, &paths, &["--fix", "image"]);
    assert_ok(&prop, "image-mode propose");
    let patch = fs::read_to_string(&paths.patch).unwrap();
    assert!(patch.contains("+    runs-on: ubuntu-26.04"));
    assert!(
        !patch.contains("apt-get"),
        "image mode must not insert a package step: {patch}"
    );

    let recipe_path = paths.migration.join("image-recipe.sh");
    let recipe = fs::read_to_string(&recipe_path).unwrap();
    assert!(recipe.contains("review only; not applied automatically"));
    assert!(recipe.contains("apt-get install -y --no-install-recommends rsync"));
    assert!(recipe.contains("Target runner label: ubuntu-26.04"));
    let manual = fs::read_to_string(paths.migration.join("manual-verify.yml")).unwrap();
    assert!(manual.contains("runs-on: \"ubuntu-26.04\""));
    assert!(!manual.contains("apt-get install"));

    let rep = capture(
        &repo,
        &paths.with_rsync,
        "repaired",
        &paths.repaired,
        &[],
        &["bash", "site/build.sh"],
    );
    assert_ok(&rep, "repaired capture in image mode");
    let mig_s = paths.migration.to_string_lossy().into_owned();
    let rep_s = paths.repaired.to_string_lossy().into_owned();
    let patch_s = paths.patch.to_string_lossy().into_owned();
    let fin_s = paths.final_dir.to_string_lossy().into_owned();
    let ver = run_in(
        &repo,
        &[
            "verify", &mig_s, &rep_s, "--patch", &patch_s, "--out", &fin_s,
        ],
    );
    assert_ok(&ver, "verify in image mode");
    let manifest = read_json(&paths.final_dir.join("manifest.json"));
    assert_eq!(manifest["candidate_fix"]["mode"], "image-prerequisite");
    assert_eq!(manifest["verification_level"], "build-command");
    assert!(paths.final_dir.join("image-recipe.sh").exists());
}

#[test]
fn synthetic_records_cannot_earn_hosted_runner_badge() {
    let root = temp_root("vestigium hosted gate");
    let repo = root.path().join("repo with spaces");
    make_repo(&repo);
    let with_rsync = make_bin_dir(root.path(), "bin with rsync", true, false);
    let without_rsync = make_bin_dir(root.path(), "bin without rsync", false, false);
    init_repo(&repo);

    let hosted_env = [
        ("VESTIGIUM_RUNNER_KIND", "github-hosted"),
        ("GITHUB_ACTIONS", "true"),
        ("RUNNER_ENVIRONMENT", "github-hosted"),
        ("GITHUB_RUN_ID", "123456"),
        ("ImageOS", "ubuntu24"),
        ("ImageVersion", "20261225.1"),
    ];
    let out_dir = root.path().join("records");
    fs::create_dir_all(&out_dir).unwrap();
    let old = out_dir.join("old.json");
    let new = out_dir.join("new.json");
    let repaired = out_dir.join("fixed.json");
    let migration = out_dir.join("migration");
    let patch = out_dir.join("candidate.patch");
    let final_dir = out_dir.join("final");

    assert_ok(
        &capture(
            &repo,
            &with_rsync,
            "source",
            &old,
            &hosted_env,
            &["bash", "site/build.sh"],
        ),
        "hosted source",
    );
    let target = capture(
        &repo,
        &without_rsync,
        "target",
        &new,
        &hosted_env,
        &["bash", "site/build.sh"],
    );
    assert_eq!(target.status.code(), Some(127));
    let old_json = read_json(&old);
    let new_json = read_json(&new);
    assert_eq!(old_json["environment"]["runner_kind"], "github-hosted");
    assert_eq!(new_json["environment"]["runner_kind"], "github-hosted");
    assert_eq!(new_json["synthetic"], true);
    assert_eq!(
        new_json["environment"]["image_identifier"],
        "ubuntu24-20261225.1"
    );

    let old_s = old.to_string_lossy().into_owned();
    let new_s = new.to_string_lossy().into_owned();
    let mig_s = migration.to_string_lossy().into_owned();
    assert_ok(
        &run_in(&repo, &["compare", &old_s, &new_s, "--out", &mig_s]),
        "hosted compare",
    );
    let patch_s = patch.to_string_lossy().into_owned();
    assert_ok(
        &run_in(
            &repo,
            &[
                "propose",
                &mig_s,
                "--target",
                "ubuntu-26.04",
                "--out",
                &patch_s,
            ],
        ),
        "hosted propose",
    );
    assert_ok(
        &capture(
            &repo,
            &with_rsync,
            "repaired",
            &repaired,
            &hosted_env,
            &["bash", "site/build.sh"],
        ),
        "hosted repaired",
    );
    let rep_s = repaired.to_string_lossy().into_owned();
    let fin_s = final_dir.to_string_lossy().into_owned();
    let ver = run_in(
        &repo,
        &[
            "verify", &mig_s, &rep_s, "--patch", &patch_s, "--out", &fin_s,
        ],
    );
    assert_ok(&ver, "hosted verify");
    let manifest = read_json(&final_dir.join("manifest.json"));
    assert_eq!(manifest["verification"]["verified"], true);
    assert_eq!(manifest["verification_level"], "build-command");
    assert_eq!(manifest["actual_hosted_runner_badge"], false);
    assert!(manifest["verification"]["unknowns"]
        .to_string()
        .contains("synthetic"));
}

#[test]
fn multiple_missing_tools_yield_bundle_success_only() {
    let root = temp_root("vestigium bundle");
    let repo = root.path().join("repo with spaces");
    make_repo(&repo);
    fs::write(
        repo.join("site/build.sh"),
        r#"#!/usr/bin/env bash
set -euo pipefail
missing=0
if ! rsync --version >/dev/null 2>&1; then echo "rsync: command not found" >&2; missing=1; fi
if ! jq --version >/dev/null 2>&1; then echo "jq: command not found" >&2; missing=1; fi
if [ "$missing" -ne 0 ]; then exit 127; fi
mkdir -p site/dist
rsync -a --delete site/src/ site/dist/
"#,
    )
    .unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-qm", "bundle fixture"]);
    init_repo(&repo);

    let with_bin = make_bin_dir(root.path(), "bin with rsync", true, false);
    let without_bin = make_bin_dir(root.path(), "bin without tools", false, false);
    let jq_src = if Path::new("/usr/bin/jq").exists() {
        PathBuf::from("/usr/bin/jq")
    } else {
        which("jq")
    };
    fs::copy(&jq_src, with_bin.join("jq")).unwrap();
    let mut perms = fs::metadata(with_bin.join("jq")).unwrap().permissions();
    use std::os::unix::fs::PermissionsExt;
    perms.set_mode(0o755);
    fs::set_permissions(with_bin.join("jq"), perms).unwrap();

    let out_dir = root.path().join("records");
    fs::create_dir_all(&out_dir).unwrap();
    let old = out_dir.join("old.json");
    let new = out_dir.join("new.json");
    let repaired = out_dir.join("fixed.json");
    let migration = out_dir.join("migration");
    let patch = out_dir.join("candidate.patch");
    let final_dir = out_dir.join("final");

    assert_ok(
        &capture(
            &repo,
            &with_bin,
            "source",
            &old,
            &[],
            &["bash", "site/build.sh"],
        ),
        "bundle source",
    );
    let tgt = capture(
        &repo,
        &without_bin,
        "target",
        &new,
        &[],
        &["bash", "site/build.sh"],
    );
    assert_eq!(tgt.status.code(), Some(127));
    let old_s = old.to_string_lossy().into_owned();
    let new_s = new.to_string_lossy().into_owned();
    let mig_s = migration.to_string_lossy().into_owned();
    assert_ok(
        &run_in(&repo, &["compare", &old_s, &new_s, "--out", &mig_s]),
        "bundle compare",
    );
    let findings = read_json(&migration.join("findings.json"));
    let list = findings["findings"].as_array().unwrap();
    assert_eq!(list.len(), 2, "two tools should be suspected: {findings}");
    let tools: Vec<&str> = list
        .iter()
        .map(|f| f["candidate_dependency"]["tool"].as_str().unwrap())
        .collect();
    assert_eq!(tools, vec!["rsync", "jq"]);

    let patch_s = patch.to_string_lossy().into_owned();
    assert_ok(
        &run_in(
            &repo,
            &[
                "propose",
                &mig_s,
                "--target",
                "ubuntu-26.04",
                "--out",
                &patch_s,
            ],
        ),
        "bundle propose",
    );
    let patch_text = fs::read_to_string(&patch).unwrap();
    assert!(patch_text.contains("sudo apt-get install -y --no-install-recommends rsync jq"));

    assert_ok(
        &capture(
            &repo,
            &with_bin,
            "repaired",
            &repaired,
            &[],
            &["bash", "site/build.sh"],
        ),
        "bundle repaired",
    );
    let rep_s = repaired.to_string_lossy().into_owned();
    let fin_s = final_dir.to_string_lossy().into_owned();
    let ver = run_in(
        &repo,
        &[
            "verify", &mig_s, &rep_s, "--patch", &patch_s, "--out", &fin_s,
        ],
    );
    assert_ok(&ver, "bundle verify");
    let manifest = read_json(&final_dir.join("manifest.json"));
    assert_eq!(manifest["verification"]["verified"], true);
    assert_eq!(manifest["verification"]["bundle_only"], true);
    assert_eq!(manifest["verification_level"], "build-command");
    let final_findings = read_json(&final_dir.join("findings.json"));
    assert!(final_findings["findings"]
        .as_array()
        .unwrap()
        .iter()
        .all(|f| f["state"] == "suspected"));
    let html = fs::read_to_string(final_dir.join("report.html")).unwrap();
    assert!(html.contains("bundle success only"));
}
