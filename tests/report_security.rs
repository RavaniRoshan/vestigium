mod common;

use common::*;
use std::fs;
use vestigium::evidence::{FindingsFile, Manifest};
use vestigium::report::render_report;

fn run_demo_migration(root: &std::path::Path) -> (std::path::PathBuf, std::path::PathBuf) {
    let repo = root.join("repo with spaces");
    make_repo(&repo);
    let with_rsync = make_bin_dir(root, "bin with rsync", true, false);
    let without_rsync = make_bin_dir(root, "bin without rsync", false, false);

    let init = run_in(
        &repo,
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
    assert_ok(&init, "init");

    let out_dir = root.join("out with spaces");
    fs::create_dir_all(&out_dir).unwrap();
    let old = out_dir.join("old.json");
    let target = out_dir.join("new.json");
    let migration = out_dir.join("migration");
    let patch = out_dir.join("candidate.patch");

    let old_s = old.to_string_lossy().into_owned();
    let target_s = target.to_string_lossy().into_owned();
    assert_ok(
        &run_in_path(
            &repo,
            &with_rsync,
            &[],
            &["capture", "--role", "source", "--out", &old_s],
            &["bash", "site/build.sh"],
        ),
        "source capture",
    );
    assert_eq!(
        run_in_path(
            &repo,
            &without_rsync,
            &[],
            &["capture", "--role", "target", "--out", &target_s],
            &["bash", "site/build.sh"],
        )
        .status
        .code(),
        Some(127)
    );
    let mig_s = migration.to_string_lossy().into_owned();
    let cmp = run_in(&repo, &["compare", &old_s, &target_s, "--out", &mig_s]);
    assert_ok(&cmp, "compare");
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
    assert_ok(&prop, "propose");
    (migration, patch)
}

#[test]
fn report_escapes_untrusted_text_and_drops_seeded_fake_secrets() {
    let root = temp_root("vestigium security");
    let (migration, patch_path) = run_demo_migration(root.path());
    let patch_text = fs::read_to_string(&patch_path).unwrap();

    let mut manifest: Manifest =
        serde_json::from_str(&fs::read_to_string(migration.join("manifest.json")).unwrap())
            .unwrap();
    let mut findings: FindingsFile =
        serde_json::from_str(&fs::read_to_string(migration.join("findings.json")).unwrap())
            .unwrap();

    let secret = "ghp_FAKE_SEEDED_SECRET_987654";
    manifest.records.source.selected_step.as_mut().unwrap().name =
        format!("<script>alert('x')</script> TOKEN={secret}");
    manifest.records.source.command.display =
        format!("bash /home/admin/private/build.sh TOKEN={secret}");
    manifest.records.target.environment.image_identifier =
        Some(format!("https://private.example/repo?token={secret}"));
    findings.findings[0].observed_fact =
        format!("Injected <img src=x onerror=alert(1)> at /home/admin/private with {secret}");
    findings.findings[0].affected_step.step_name = "<script>alert('x')</script>".to_string();

    let html = render_report(&manifest, &findings, Some(&patch_text), None);

    for forbidden in [
        "<script",
        "<img src=x",
        secret,
        "/home/admin",
        "private.example",
        "onerror=alert(1)>",
    ] {
        assert!(!html.contains(forbidden), "report leaked {forbidden}");
    }
    assert!(
        html.contains("&lt;script&gt;alert('x')&lt;/script&gt;"),
        "escaped script missing"
    );
    assert!(
        html.contains("&lt;img src=x onerror=alert(1)&gt;"),
        "escaped img missing"
    );
    assert!(
        html.contains("&lt;redacted&gt;"),
        "redaction marker missing"
    );
    assert!(
        html.contains("&lt;redacted-url&gt;"),
        "url redaction marker missing"
    );
    assert!(
        html.contains("&lt;redacted-path&gt;"),
        "path redaction marker missing"
    );
    assert!(!html.contains("<link"));
    assert!(!html.contains("<iframe"));
}

#[test]
fn report_dir_rerun_preserves_user_notes_and_refuses_foreign_directory() {
    let root = temp_root("vestigium preserve");
    let repo = root.path().join("repo with spaces");
    make_repo(&repo);
    let with_rsync = make_bin_dir(root.path(), "bin with rsync", true, false);
    let without_rsync = make_bin_dir(root.path(), "bin without rsync", false, false);

    let old = root.path().join("old.json");
    let new = root.path().join("new.json");
    let migration = root.path().join("migration");
    let old_s = old.to_string_lossy().into_owned();
    let new_s = new.to_string_lossy().into_owned();
    let mig_s = migration.to_string_lossy().into_owned();

    assert_ok(
        &run_in(
            &repo,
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
        ),
        "init",
    );
    assert_ok(
        &run_in_path(
            &repo,
            &with_rsync,
            &[],
            &["capture", "--role", "source", "--out", &old_s],
            &["bash", "site/build.sh"],
        ),
        "source",
    );
    assert_eq!(
        run_in_path(
            &repo,
            &without_rsync,
            &[],
            &["capture", "--role", "target", "--out", &new_s],
            &["bash", "site/build.sh"],
        )
        .status
        .code(),
        Some(127)
    );
    assert_ok(
        &run_in(&repo, &["compare", &old_s, &new_s, "--out", &mig_s]),
        "compare",
    );

    fs::write(migration.join("my-notes.txt"), "keep this user file").unwrap();
    let patch = root.path().join("candidate.patch");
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
        "propose rerun in existing report dir",
    );
    assert_eq!(
        fs::read_to_string(migration.join("my-notes.txt")).unwrap(),
        "keep this user file"
    );

    // A non-empty directory that is not a Vestigium report is never clobbered.
    let foreign = root.path().join("foreign");
    fs::create_dir_all(&foreign).unwrap();
    fs::write(foreign.join("important.txt"), "do not delete").unwrap();
    let foreign_s = foreign.to_string_lossy().into_owned();
    let cmp = run_in(&repo, &["compare", &old_s, &new_s, "--out", &foreign_s]);
    assert_eq!(cmp.status.code(), Some(2));
    assert_eq!(
        fs::read_to_string(foreign.join("important.txt")).unwrap(),
        "do not delete"
    );
    assert!(!foreign.join("manifest.json").exists());
}
