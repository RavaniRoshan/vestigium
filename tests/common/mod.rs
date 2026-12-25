#![allow(dead_code)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

pub fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_vestigium")
}

pub const SAMPLE_WORKFLOW: &str =
    include_str!("../../examples/static-site/.github/workflows/pages.yml");
pub const SAMPLE_INDEX: &str = include_str!("../../examples/static-site/site/src/index.html");
pub const SAMPLE_CSS: &str = include_str!("../../examples/static-site/site/src/app.css");

/// Create a temp directory whose path contains spaces.
pub fn temp_root(prefix: &str) -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix(&format!("{prefix} "))
        .tempdir()
        .expect("temp dir")
}

pub fn which(name: &str) -> PathBuf {
    let path = std::env::var_os("PATH").unwrap_or_default();
    for dir in std::env::split_paths(&path) {
        let candidate = dir.join(name);
        if let Ok(meta) = fs::metadata(&candidate) {
            if meta.is_file() && meta.permissions().mode() & 0o111 != 0 {
                return candidate;
            }
        }
    }
    panic!("required test prerequisite '{name}' was not found on PATH");
}

/// Create a static-site repo from the checked-in example and make one clean commit.
pub fn make_repo(repo: &Path) {
    fs::create_dir_all(repo.join(".github/workflows")).unwrap();
    fs::create_dir_all(repo.join("site/src")).unwrap();
    fs::write(repo.join(".github/workflows/pages.yml"), SAMPLE_WORKFLOW).unwrap();
    fs::write(
        repo.join("site/build.sh"),
        include_str!("../../examples/static-site/site/build.sh"),
    )
    .unwrap();
    fs::write(repo.join("site/src/index.html"), SAMPLE_INDEX).unwrap();
    fs::write(repo.join("site/src/app.css"), SAMPLE_CSS).unwrap();
    fs::write(repo.join(".gitignore"), "/.vestigium/\n/site/dist/\n").unwrap();
    git(repo, &["init", "-q"]);
    git(repo, &["config", "user.email", "demo@example.invalid"]);
    git(repo, &["config", "user.name", "Vestigium Test"]);
    git(repo, &["add", "."]);
    git(repo, &["commit", "-qm", "sample static site"]);
}

pub fn git(repo: &Path, args: &[&str]) {
    let output = Command::new("git")
        .args(args)
        .current_dir(repo)
        .output()
        .expect("git");
    assert!(
        output.status.success(),
        "git {:?} failed: {}\n{}",
        args,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

/// Build a controlled executable directory. Only the listed tools are present.
/// `rsync` is a real copy of the installed binary; the rest are symlinks to the
/// host tools. This intentionally does not remove any system package.
pub fn make_bin_dir(root: &Path, name: &str, with_rsync: bool, with_dpkg: bool) -> PathBuf {
    let dir = root.join(name);
    fs::create_dir_all(&dir).unwrap();
    let tools: &[&str] = &["bash", "mkdir", "git"];
    for tool in tools {
        let dst = dir.join(tool);
        let _ = fs::remove_file(&dst);
        std::os::unix::fs::symlink(which(tool), &dst).unwrap();
    }
    if with_dpkg {
        let dst = dir.join("dpkg-query");
        let _ = fs::remove_file(&dst);
        std::os::unix::fs::symlink(which("dpkg-query"), &dst).unwrap();
    }
    if with_rsync {
        let dst = dir.join("rsync");
        fs::copy(which("rsync"), &dst).unwrap();
        let mut perms = fs::metadata(&dst).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&dst, perms).unwrap();
    }
    dir
}

pub fn run_in(cwd: &Path, args: &[&str]) -> Output {
    Command::new(bin())
        .current_dir(cwd)
        .args(args)
        .output()
        .expect("run vestigium")
}

pub fn run_in_path(
    cwd: &Path,
    path_dir: &Path,
    extra_env: &[(&str, &str)],
    args: &[&str],
    command: &[&str],
) -> Output {
    let mut cmd = Command::new(bin());
    cmd.current_dir(cwd)
        .env("PATH", path_dir)
        .env("VESTIGIUM_RUNNER_KIND", "emulated")
        .env("VESTIGIUM_IMAGE_ID", "emulated:ubuntu-24.04")
        .env("VESTIGIUM_SYNTHETIC", "1")
        .args(args);
    for (k, v) in extra_env {
        cmd.env(k, v);
    }
    if !command.is_empty() {
        cmd.arg("--");
        cmd.args(command);
    }
    cmd.output().expect("run vestigium with controlled PATH")
}

pub fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

pub fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

pub fn read_json(path: &Path) -> serde_json::Value {
    serde_json::from_str(&fs::read_to_string(path).expect("read json")).expect("parse json")
}

pub fn assert_ok(o: &Output, what: &str) {
    assert!(
        o.status.success(),
        "{what} failed: exit={:?}\nstdout={}\nstderr={}",
        o.status.code(),
        stdout(o),
        stderr(o)
    );
}
