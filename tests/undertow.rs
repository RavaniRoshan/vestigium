//! Contract test for the Undertow v1 import mapping.
//!
//! NOTE: This fixture is a synthetic contract sample, not a live Undertow
//! installation. The exact manual verification path for a real export is in
//! README.md ("Undertow import") and docs/decisions.md.

use std::process::Command;

const EXPORT: &str = r#"{
  "schema_version": "undertow.export.v1",
  "run_id": "utw-contract-001",
  "timestamp": "2026-12-24T10:00:00Z",
  "duration_ms": 321,
  "platform": {
    "os": "ubuntu",
    "os_version": "22.04",
    "os_pretty_name": "Ubuntu 22.04.4 LTS",
    "architecture": "x86_64",
    "image": "ubuntu-22.04"
  },
  "repository": {
    "revision": "1111111111111111111111111111111111111111",
    "tracked_changes": "clean"
  },
  "command": ["bash", "site/build.sh"],
  "build_input_digest": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
  "exit_code": 0,
  "runner_kind": "github-hosted",
  "events": [
    {"type": "exec", "exe": "/usr/bin/rsync", "argv": ["rsync", "-a", "site/src/", "site/dist/"], "result": "success"},
    {"type": "open", "path": "/home/private/customer/secret.txt", "result": "failed"},
    {"type": "open", "path": "/etc/os-release", "result": "success"},
    {"type": "exec", "exe": "/tmp/private/helper", "argv": ["helper", "TOKEN=super-secret-value"], "result": "failed"},
    {"type": "exec", "exe": "ext:per-run-digest-abc123", "argv": ["ext:per-run-digest-abc123"], "result": "success"}
  ],
  "tracer": {"blocked": false, "truncated": false},
  "complete": true,
  "output_checks": [
    {
      "path": "site/dist",
      "exists": true,
      "file_count": 1,
      "digest": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
      "files": [{"path": "index.html", "sha256": "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc", "size": 12}],
      "excluded": []
    }
  ],
  "stdout": "built",
  "stderr": "token=super-secret-value"
}"#;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_vestigium")
}

#[test]
fn undertow_v1_contract_maps_successful_exec_and_drops_raw_paths() {
    let dir = tempfile::tempdir().unwrap();
    let export = dir.path().join("export.json");
    let out = dir.path().join("imported.json");
    std::fs::write(&export, EXPORT).unwrap();
    let output = Command::new(bin())
        .args([
            "import-undertow",
            export.to_str().unwrap(),
            "--role",
            "source",
            "--out",
            out.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "import failed: {}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let text = std::fs::read_to_string(&out).unwrap();
    let value: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(value["imported_from"]["authenticated"], false);
    assert_eq!(value["imported_from"]["raw_paths_collected"], false);
    assert_eq!(value["imported_from"]["export_file_name"], "export.json");
    // Successful exec events are execution evidence.
    assert!(value["executed_tools"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v == "rsync"));
    // Raw paths, argv secrets and raw stderr never enter the record.
    for forbidden in [
        "/home/private",
        "secret.txt",
        "/tmp/private",
        "super-secret-value",
        "ext:per-run-digest-abc123",
        "/usr/bin/rsync",
    ] {
        assert!(!text.contains(forbidden), "leaked {forbidden} in {text}");
    }
    // A failed file open is not turned into a package/tool dependency.
    assert!(value["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .all(|d| d["code"] != "MISSING_EXECUTABLE"));
}

#[test]
fn blocked_or_truncated_undertow_export_is_incomplete_with_recovery_hint() {
    let dir = tempfile::tempdir().unwrap();
    let export = dir.path().join("blocked.json");
    let out = dir.path().join("blocked-out.json");
    let blocked = EXPORT
        .replace("\"blocked\": false", "\"blocked\": true")
        .replace("\"complete\": true", "\"complete\": false");
    std::fs::write(&export, blocked).unwrap();
    let output = Command::new(bin())
        .args([
            "import-undertow",
            export.to_str().unwrap(),
            "--role",
            "target",
            "--out",
            out.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    // Incomplete export still writes a record; exit code reflects the export.
    assert_eq!(output.status.code(), Some(3));
    let value: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&out).unwrap()).unwrap();
    assert_eq!(value["capture"]["complete"], false);
    let gaps = value["capture"]["gaps"].to_string();
    assert!(gaps.contains("tracer was blocked"));
    assert!(gaps.contains("recovery") || gaps.contains("rerun"));
}
