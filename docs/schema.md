# Vestigium data schema (v1)

Vestigium uses JSON records with explicit schema strings. Readers check the schema before mapping fields, and report directories carry SHA-256 content hashes so an accidental mixup is detected instead of silently accepted.

| Artifact | Schema version string | Producer | Consumer |
| --- | --- | --- | --- |
| `.vestigium/config.json` | `vestigium.config.v1` | `vestigium init` | `capture`, `import-undertow` |
| run record (`old.json`, `new.json`, `fixed.json`) | `vestigium.run.v1` | `capture`, `import-undertow` | `compare`, `verify` |
| `findings.json` | `vestigium.findings.v1` | `compare`, updated by `propose`/`verify` | `propose`, `verify` |
| `manifest.json` | `vestigium.manifest.v1` | `compare`, updated by `propose`, written by `verify` | `propose`, `verify`, operators |
| Undertow export input | `undertow.export.v1` | External Undertow exporter (fixture only so far) | `import-undertow` |

There is no global mutable database. Every artifact is a file written atomically (temporary sibling + rename); report directories are staged in a temporary directory and finalized atomically, or updated file-by-file with `manifest.json` last.

## 1. Config: `vestigium.config.v1`

Path: `.vestigium/config.json`.

```json
{
  "schema_version": "vestigium.config.v1",
  "workflow_path": ".github/workflows/pages.yml",
  "workflow_sha256": "2aac3d7194f9cf6d8c790529e061ec9c3b3947720eefae6d56a8e1334203d2c5",
  "job_id": "deploy",
  "job_name": null,
  "runner_label": "ubuntu-22.04",
  "step_index": 4,
  "step_name": "Build site",
  "step_run": "bash site/build.sh",
  "output_dirs": ["site/dist"],
  "output_excludes": [],
  "job_line_start": 12,
  "job_line_end": 25,
  "runner_line": 14,
  "build_step_line": 24,
  "setup_actions": [
    {
      "name": "Checkout",
      "uses": "actions/checkout@v4",
      "with": {}
    },
    {
      "name": "Setup Node",
      "uses": "actions/setup-node@v4",
      "with": {"node-version": "20"}
    },
    {
      "name": "Configure Pages",
      "uses": "actions/configure-pages@v5",
      "with": {}
    }
  ],
  "created_at": "2026-12-25T08:47:49Z"
}
```

Notes:

- `step_index` is **one-based**.
- `job_line_start`, `job_line_end`, `runner_line` and `build_step_line` are one-based source line anchors used to produce a minimal patch without reserializing the YAML.
- `setup_actions[].with` contains only short scalar literals; values containing `${{`, `secrets.`, newlines or more than 200 bytes are omitted.
- `init` prints the resolved step name and command before saving this file.

## 2. Run record: `vestigium.run.v1`

Required concepts and fields:

| Field | Description |
| --- | --- |
| `schema_version` | `"vestigium.run.v1"` |
| `role` | `"source"`, `"target"` or `"repaired"` |
| `run_id` | Generated `run-<UTC timestamp>-<12 hex>` (or imported run id) |
| `started_at`, `finished_at` | UTC RFC 3339 timestamps (`YYYY-MM-DDTHH:MM:SSZ`) |
| `duration_ms` | Total capture duration in milliseconds |
| `repository.revision` | Git `HEAD` hash or `null` if unavailable |
| `repository.tracked_changes` | `status`: `"clean"`, `"dirty"` or `"unknown"`; `changed_files` relative paths (up to 100) |
| `build_input_digest` | SHA-256 over worktree file paths and bytes, excluding the selected workflow, `.vestigium/`, `target/`, declared output dirs, the output record and raw log. `null` if no files could be read. |
| `workflow` | `{path, sha256, job_id, job_name, runner_label}` or `null` |
| `selected_step` | `{index, name, run, output_dirs, output_excludes, job_line_start, job_line_end, runner_line, build_step_line}` or `null` |
| `command` | `{redacted_argv, display, fingerprint}` |
| `command.fingerprint` | SHA-256 of NUL-joined normalized argv; `argv[0]` is reduced to its basename |
| `environment` | `{os_id, os_version_id, os_pretty_name, architecture, runner_kind, image_identifier, evidence_origin}` |
| `environment.runner_kind` | `"local"`, `"emulated"`, `"github-hosted"`, or `"imported"` (Undertow may use imported) |
| `tools[]` | Audited allowlist checks — see below |
| `executed_tools` | Basenames observed from successful Undertow exec events (empty for direct capture) |
| `child` | `{exit_code, signal, success, cancelled, internal_failure}` |
| `declared_outputs[]` | `{path, exists, file_count, digest, files[], excluded[]}` |
| `diagnostics[]` | `{code, tool, message}` using fixed messages, never raw stderr |
| `capture` | `{complete, stdout_truncated, stderr_truncated, gaps[]}` |
| `evidence_origin` | Map of field/group name to origin string, e.g. `environment -> probe:/etc/os-release+env`, `tools.package -> probe:dpkg-query` |
| `imported_from` | `null` for direct capture, otherwise Undertow metadata with `authenticated: false` |
| `raw_logs` | `{included, file_name, stdout_truncated, stderr_truncated}`; raw log is only written with `--raw-logs` |
| `synthetic` | `true` when `VESTIGIUM_SYNTHETIC=1` |

### Tool inventory entry (`tools[]`)

Each entry is limited to one of the audited tools `rsync`, `jq`, `python3`, `pip3`:

```json
{
  "tool": "rsync",
  "executable": "rsync",
  "package": "rsync",
  "resolved": false,
  "resolved_via": "not-found",
  "package_installed": true,
  "package_version": "3.2.8-0ubuntu0.24.04.2",
  "package_owner": "dpkg",
  "path_mismatch": true,
  "binary_off_path": true,
  "version": null,
  "module_pip_available": null,
  "module_pip_version": null,
  "launcher_interpreter_version": null,
  "diagnostic_codes": ["MISSING_EXECUTABLE", "PATH_MISMATCH"],
  "evidence_origin": {
    "executable": "probe:PATH",
    "package": "probe:dpkg-query",
    "version": "unavailable:executable-not-resolved"
  }
}
```

- `resolved` means executable found on the captured `PATH`.
- `package_installed` is `true`/`false` only when a Debian-family `dpkg-query` succeeded; otherwise it is `null` and `package_owner` is `"unknown"`.
- `path_mismatch` means the package is reported installed but the executable did not resolve on the captured `PATH`.
- `binary_off_path` means `dpkg-query -L` listed an executable file for that package even though it was not on `PATH`; the absolute path is never stored.
- `python3` additionally probes `python3 -m pip --version` (`module_pip_available`, `module_pip_version`).
- `pip3` additionally records the interpreter version parsed from `pip --version` (`launcher_interpreter_version`) and `INTERPRETER_INCOMPATIBLE` when the launcher probe fails.
- Versions are parsed from bounded probe output; raw probe stdout/stderr and paths are discarded.

### Declared output check

```json
{
  "path": "site/dist",
  "exists": true,
  "file_count": 2,
  "digest": "78e91713f2a13f1a256b7cd91c02e3350e775e624d954813d0f1aa0095da2463",
  "files": [
    {"path": "app.css", "sha256": "bf11294f977c72a424a20dcaf5a4a30edae2f1744d876418a561a2fa6852ee55", "size": 146},
    {"path": "index.html", "sha256": "70bca8b1f2febf67ee0fe195807b628cd7ac370f1770ac908eaf6595b6386203", "size": 323}
  ],
  "excluded": []
}
```

`digest` is SHA-256 over sorted lines `relative/path\0sha256\n`. `excluded` lists files skipped by configured `--output-exclude` globs; exclusions are also listed in the HTML report.

### Capture diagnostics and completeness

Fixed diagnostic codes currently emitted by capture and import:

- `MISSING_EXECUTABLE` — build output named an allowlisted tool that could not be found.
- `EXEC_FAILED` — imported Undertow exec event for an allowlisted tool did not report success and no successful event existed.
- `INTERPRETER_INCOMPATIBLE` — interpreter/executable-format or resolved interpreter probe failure.
- `COMMAND_NOT_FOUND` / `COMMAND_NOT_EXECUTABLE` — exit 127/126 without a tool-specific match.
- `CANCELLED` — operator signal caused process-group termination.
- `NOT_OBSERVED` — imported Undertow tool check with no successful exec event.

`capture.complete` is `false` for Undertow exports marked blocked/truncated/incomplete. Other environment limitations (for example missing `dpkg-query`, missing config, or an output bound hit) are listed in `capture.gaps` so missing data stays visible. Check `capture.stdout_truncated` / `stderr_truncated` for the 262,144-byte per-stream bound.

Capture never logs raw command output into the run record. `--raw-logs` writes `<out>.raw.log` locally and records its basename in `raw_logs.file_name`; it may contain secrets and is deliberately opt-in.

## 3. Findings: `vestigium.findings.v1`

```json
{
  "schema_version": "vestigium.findings.v1",
  "migration_id": "mig-0e6c0c48f4cf",
  "generated_at": "2026-12-25T08:47:50Z",
  "verdict": "migration-candidate",
  "findings": [
    {
      "rule_id": "RM-MISSING-EXECUTABLE",
      "state": "suspected",
      "affected_step": {
        "workflow_path": ".github/workflows/pages.yml",
        "job_id": "deploy",
        "step_index": 4,
        "step_name": "Build site",
        "command": "bash site/build.sh",
        "job_line_start": 12,
        "job_line_end": 25,
        "build_step_line": 24
      },
      "observed_fact": "Source run exited 0 and resolved 'rsync' on PATH. Target run exited 127 and emitted MISSING_EXECUTABLE for 'rsync'; the target executable probe did not resolve it. Target package state: package 'rsync' ownership is unknown (dpkg-query was unavailable or could not identify it).",
      "source_record_pointer": "old.json:tools[tool=rsync]; new.json:tools[tool=rsync]",
      "candidate_dependency": {
        "tool": "rsync",
        "package": "rsync",
        "package_component": "main"
      },
      "proposed_change": {
        "kind": "workflow-setup-step",
        "description": "Apply 'workflow-setup-step' via the candidate patch ...",
        "packages": ["rsync"],
        "tools": ["rsync"],
        "patchable": true
      },
      "reason": "The target failed with MISSING_EXECUTABLE for 'rsync' while the source resolved it; the dependency is suspected but is not confirmed until a repaired target passes with equivalent outputs. ...",
      "patchable": true
    }
  ],
  "non_findings": [
    {
      "code": "TOOL_PROBED_NOT_USED",
      "tool": "jq",
      "note": "Target could not resolve 'jq', but no selected diagnostic implicated it in the build failure; no dependency is confirmed."
    }
  ],
  "candidate_fix": null,
  "verification": null
}
```

State values and meaning:

| State | Meaning |
| --- | --- |
| `observed` | A directly captured fact (e.g. PATH mismatch, output mismatch). Does not necessarily mean a patch is safe. |
| `suspected` | Missing allowlisted tool explains target failure; no repaired run has confirmed it yet. |
| `confirmed-on-target` | Set by `verify` only after all checks pass and the candidate is a single fix. |
| `unresolved` | Evidence is missing or inconsistent; comparison/verification cannot proceed. |
| `unsupported` | The dependency or workflow form is outside the v1 allowlist. |

`candidate_fix`, once generated by `propose`, has this shape:

```json
{
  "mode": "workflow-setup-step",
  "target_runner_label": "ubuntu-26.04",
  "source_runner_label": "ubuntu-22.04",
  "tools": ["rsync"],
  "packages": ["rsync"],
  "package_source_notes": [
    "Package 'rsync' is in Ubuntu component 'main': standard Ubuntu apt sources are sufficient when that component is enabled."
  ],
  "patch": {
    "file_name": "candidate.patch",
    "sha256": "97156317c6365da57c8e36ab5b97acaab6674f9ca13a62066a6cb23d42490ab4",
    "mode": "workflow-setup-step",
    "source_runner_label": "ubuntu-22.04",
    "target_runner_label": "ubuntu-26.04",
    "tools": ["rsync"],
    "packages": ["rsync"],
    "package_source_notes": ["..."],
    "empty": false,
    "source_workflow_sha256": "2aac3d7194f9cf6d8c790529e061ec9c3b3947720eefae6d56a8e1334203d2c5",
    "patched_workflow_sha256": "2843bf3a652928014fd395cc1fad6ed6cca39fc8f86e589009e0d35c1118392f"
  },
  "image_recipe": null,
  "manual_workflow": {
    "file_name": "manual-verify.yml",
    "sha256": "487a86ed4184f79b60611acb4b23704d8c9cc0091f093b46773ac13485620f26"
  }
}
```

`mode` is `"workflow-setup-step"` (default) or `"image-prerequisite"` (`--fix image`). Image mode has `image_recipe` instead of an inserted workflow step.

## 4. Manifest: `vestigium.manifest.v1`

```json
{
  "schema_version": "vestigium.manifest.v1",
  "kind": "verification",
  "generated_at": "2026-12-25T08:47:50Z",
  "migration_id": "mig-...",
  "verdict": "verified",
  "verification_level": "build-command",
  "actual_hosted_runner_badge": false,
  "workflow_verification": "not-performed",
  "inputs": {
    "source": {"file_name": "old.json", "role": "source", "sha256": "...", "run_id": "..."},
    "target": {"file_name": "new.json", "role": "target", "sha256": "...", "run_id": "..."},
    "repaired": {"file_name": "fixed.json", "role": "repaired", "sha256": "...", "run_id": "..."}
  },
  "records": {"source": {}, "target": {}, "repaired": {}},
  "findings_sha256": "...",
  "report_sha256": "...",
  "content_hashes": {
    "findings.json": "...",
    "report.html": "...",
    "candidate.patch": "...",
    "manual-verify.yml": "..."
  },
  "candidate_fix": {},
  "verification": {
    "verified": true,
    "verification_level": "build-command",
    "actual_hosted_runner_badge": false,
    "workflow_verification": "not-performed",
    "bundle_only": false,
    "checks": [
      {"id": "migration_integrity", "status": "pass", "detail": "..."},
      {"id": "candidate_patch_integrity", "status": "pass", "detail": "..."},
      {"id": "outputs_equivalent", "status": "pass", "detail": "..."}
    ],
    "setup_delta": [
      {
        "tool": "rsync",
        "package": "rsync",
        "target_resolved": false,
        "repaired_resolved": true,
        "target_package_installed": null,
        "repaired_package_installed": null,
        "candidate_patch_sha256": "..."
      }
    ],
    "unknowns": ["..."]
  }
}
```

The manifest embeds the full source, target and (after verification) repaired run records. That makes a migration directory self-contained for `propose` and `verify` without re-reading `old.json`/`new.json`.

Integrity behavior:

- `propose` checks `findings.json` bytes against `manifest.findings_sha256` and fails with exit 3 on mismatch.
- `verify` checks `findings.json` and `report.html` against manifest hashes, and `--patch` bytes against the recorded candidate patch SHA-256. Any mismatch is a failed verification (exit 4) and is shown in the final report.
- Hashes detect accidental mixups. They are not signatures and do not authenticate imported evidence.

Report directory contents:

- `manifest.json` — always
- `findings.json` — always
- `report.html` — always, self-contained offline page with inline CSS, no scripts/images/fonts/external URLs
- `candidate.patch` — in `final/` after verify; in `migration/` only if you chose that path for `propose --out`
- `manual-verify.yml` — generated by `propose` under the migration report directory, never under `.github/workflows/`
- `image-recipe.sh` — only for `--fix image`

## 5. Undertow v1 export input (synthetic contract)

See `fixtures/undertow-export-v1.json` and `tests/undertow.rs`. The importer reads only the documented fields and never stores raw paths. `ext:` values are counted as opaque and ignored for package/tool matching. The contract has not yet been checked against a live Undertow v1 export; see README’s manual verification path.

## 6. Exit codes and stream contract

| Code | Named constant | Meaning |
| --- | --- | --- |
| 0 | `EXIT_OK` | Success |
| 1 | `EXIT_INTERNAL` | Internal failure (e.g. could not write output, could not create staging dir) |
| 2 | `EXIT_USAGE` | Clap usage error, unsafe output dir, bad relative path |
| 3 | `EXIT_UNSUPPORTED` | Unsupported workflow/input, incomplete or refused comparison, incomplete import, stale anchor |
| 4 | `EXIT_VERIFY_FAILED` | `verify` checks failed |
| build status | (varies) | `capture` propagates the build exit code; cancelled signal statuses become `128 + signal` |

Machine output with `--json` is plain UTF-8 JSON on stdout. No ANSI colors are emitted anywhere. Progress, diagnostics and errors are on stderr.
