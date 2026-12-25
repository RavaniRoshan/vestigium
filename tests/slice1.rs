use std::process::Command;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_vestigium")
}

#[test]
fn slice1_init_resolves_the_fourth_step() {
    let dir = tempfile::tempdir().unwrap();
    let workflow_dir = dir.path().join(".github/workflows");
    std::fs::create_dir_all(&workflow_dir).unwrap();
    std::fs::write(
        workflow_dir.join("pages.yml"),
        include_str!("../examples/static-site/.github/workflows/pages.yml"),
    )
    .unwrap();

    let output = Command::new(bin())
        .current_dir(dir.path())
        .args([
            "init",
            "--workflow",
            ".github/workflows/pages.yml",
            "--job",
            "deploy",
            "--step",
            "4",
            "--output-dir",
            "site/dist",
        ])
        .output()
        .unwrap();

    assert!(
        output.status.success(),
        "init failed: status={:?}\nstdout={}\nstderr={}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Build site"), "stdout was: {stdout}");
    assert!(
        stdout.contains("bash site/build.sh"),
        "stdout was: {stdout}"
    );
    assert!(dir.path().join(".vestigium/config.json").exists());
}
