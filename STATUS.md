# Vestigium status

**Updated:** 2026-12-25 (UTC)
**Working directory:** `/home/shiva/savent`
**Product owner:** Roshan
**Implementer:** Kimi Code
**Environment observed:** Ubuntu 24.04.4 LTS under WSL2 (`6.18.58.1-microsoft-standard-WSL2`, x86_64), `rustc 1.99.0`, `cargo 1.99.0`, `git 2.43.0`, `rsync 3.2.8`, `python3 3.12.3`.

## What works

**Public distribution (2026-12-25):**
- Repository: https://github.com/RavaniRoshan/vestigium (public)
- Landing page: https://ravaniroshan.github.io/vestigium/ (GitHub Pages from `/docs`, HTTP 200 verified)
- Release: https://github.com/RavaniRoshan/vestigium/releases/tag/v0.1.0 (tarball + two checksum files attached)
- Synthetic showcase report: https://ravaniroshan.github.io/vestigium/showcase/report.html (HTTP 200 verified)
- Pilot request funnel: https://github.com/RavaniRoshan/vestigium/issues/new?template=pilot-request.yml
- External social posting and direct outreach remain manual (not sent).

- [x] Rust package initialized with `Cargo.toml` and pinned `Cargo.lock`.
- [x] All required modules: `src/cli`, `src/workflow`, `src/capture`, `src/inventory`, `src/evidence`, `src/rules`, `src/patch`, `src/verify`, `src/report` (plus `src/error`, `src/util`).
- [x] `vestigium init --workflow .github/workflows/pages.yml --job deploy --step 4` resolves the one-based build step, prints resolved name/command before saving `.vestigium/config.json`, and refuses unsupported workflows (matrix, reusable, containers, services, expression/list labels, duplicate keys, anchors).
- [x] `vestigium capture --role ... --out ... -- <argv>` executes only explicit argv, bounds output at 256 KiB/stream, isolates the child in its own process group, cancels on SIGINT/SIGTERM, propagates the real build exit code, records fixed diagnostic codes, computes build-input digest and declared-output SHA-256 checks, and keeps raw logs local/off by default.
- [x] Inventory for audited allowlist `rsync`, `jq`, `python3`, `pip3`: PATH resolution, Debian-family `dpkg-query`, off-PATH binary detection without storing the path, parsed versions, `python3 -m pip` module probe, and `PATH_MISMATCH` / `INTERPRETER_INCOMPATIBLE` / `UNKNOWN_PACKAGE_OWNER` distinctions.
- [x] `vestigium compare old.json new.json --out migration` writes `manifest.json`, `findings.json`, `report.html`; pure rules produce stable rules IDs and explicit non-findings. Refusals cover dirty/unknown revision, changed command, mislabeled role, empty source output, incomplete evidence, unknown target failure and PATH mismatch.
- [x] `vestigium propose migration --target ubuntu-26.04 --out candidate.patch` creates a minimal line-based unified diff, validates it with `git apply --check` in a clean temp copy, applies and reparses it, checks only declared changes, confirms a second proposal is empty, never edits the working tree, and writes `manual-verify.yml` under the report directory. `--fix image` emits `image-recipe.sh` instead of a workflow package step.
- [x] `vestigium verify migration fixed.json --patch candidate.patch --out final` checks report/patch hashes, roles, source pass, target fail, rule-consistent failure, repaired pass, clean equal revisions, common build-input digest, same command/job/step, target/repaired image identity, capture completeness, non-empty equivalent outputs, declared-only patch, baseline/hash, setup delta and manual workflow. Reports `build-command` level and never grants hosted badge to emulation/local/imported/synthetic/operator-asserted data. Empty-output repair is rejected with exit 4.
- [x] Undertow v1 import (`import-undertow` and `capture --from-undertow`) against the synthetic contract fixture: successful exec events only, failed file opens ignored as dependency evidence, `ext:` digests opaque, raw paths not stored, blocked/truncated export incomplete with recovery suggestion, imported evidence marked not independently authenticated. **Not exercised against a live Undertow export.**
- [x] Offline self-contained HTML report with maud autoescaping, inline CSS/CSP, print layout, color-independent status words, numbered patch, output comparison, unknowns, copyable local commands and rollback commands. Staged atomic report directory writes and user-file preservation tested.
- [x] `make bootstrap`, `make test`, `make demo`, `make check`, `make package`, `make clean`; docs `README.md`, `docs/schema.md`, `docs/decisions.md`, `docs/pilot.md`, `CHANGELOG.md`, `THIRD_PARTY.md`, `LICENSE`; synthetic example report in `examples/customer-report/`.

## Last test result (actually run)

### `make check` — exit 0

Command: `make check` (runs `cargo fmt --check`, `cargo clippy --locked --offline --all-targets -- -D warnings`, `cargo test --locked --offline`, `bash scripts/e2e-smoke.sh`).

Observed summary:

- Library unit tests: **41 passed, 0 failed**
- Binary unit tests: **0 passed, 0 failed**
- Acceptance integration tests (`tests/acceptance.rs`): **15 passed, 0 failed**
- Report security tests (`tests/report_security.rs`): **2 passed, 0 failed**
- First slice test (`tests/slice1.rs`): **1 passed, 0 failed**
- Undertow contract tests (`tests/undertow.rs`): **2 passed, 0 failed**
- Doc tests: **0 passed, 0 failed**
- Total: **61 passed, 0 failed**
- `E2E SMOKE: PASS (fresh directory with spaces: /tmp/vestigium smoke.uw7uV0)`
- Clippy with `-D warnings`: passed; formatting check: passed.

Notable named tests:

- `acceptance::happy_path_capture_compare_propose_verify_with_real_rsync_emulation` — PASS
- `acceptance::second_proposal_against_patched_workflow_is_empty` — PASS
- `acceptance::path_differs_while_package_installed_explains_resolution_and_refuses_patch` — PASS
- `acceptance::build_exits_zero_but_different_output_is_output_mismatch` — PASS
- `acceptance::empty_output_repair_is_rejected_even_when_build_exits_zero` — PASS
- `acceptance::dirty_revision_and_changed_command_are_refused_by_verify` — PASS
- `acceptance::stale_or_tampered_patch_is_rejected` — PASS
- `acceptance::cancelled_child_terminates_and_is_recorded_as_cancelled` — PASS
- `acceptance::capture_redacts_command_arguments_and_raw_logs_are_opt_in` — PASS
- `acceptance::failed_capture_write_preserves_existing_output_file` — PASS
- `acceptance::image_prerequisite_mode_only_changes_label_and_emits_reviewed_recipe` — PASS
- `acceptance::synthetic_records_cannot_earn_hosted_runner_badge` — PASS
- `acceptance::multiple_missing_tools_yield_bundle_success_only` — PASS
- `report_security::report_escapes_untrusted_text_and_drops_seeded_fake_secrets` — PASS
- `undertow::blocked_or_truncated_undertow_export_is_incomplete_with_recovery_hint` — PASS

### `make demo` — exit 0

- Latest generated report: `/home/shiva/savent/demo-out/fresh run.mCakoF/final/report.html`
- Source capture exit 0, target capture exit 127 with `Selected diagnostics: MISSING_EXECUTABLE:rsync`, repaired capture exit 0.
- Compare: `migration-candidate`, **1 finding**, **3 non-findings**.
- Propose: one minimal diff changing `ubuntu-22.04` → `ubuntu-26.04` and adding the allowlisted `rsync` setup step.
- Verify: `Verification: PASS`, `Verification level: build-command`, `Hosted-runner badge: NO (build-command evidence only)`.
- Output hashes matched exactly:
  - `site/dist/app.css` `bf11294f977c72a424a20dcaf5a4a30edae2f1744d876418a561a2fa6852ee55`
  - `site/dist/index.html` `70bca8b1f2febf67ee0fe195807b628cd7ac370f1770ac908eaf6595b6386203`

### `make package` — exit 0

- Artifact: `/home/shiva/savent/dist/vestigium-0.1.0-linux-x86_64.tar.gz` (974 KiB)
- SHA-256: `bebcf48621a4a298ffcbcf2068037c7c2079174fcf9f5fbc790865cfb06ad4e2`
- `sha256sum -c vestigium-0.1.0-linux-x86_64.tar.gz.sha256` → `OK`
- `sha256sum -c vestigium-0.1.0-linux-x86_64.vestigium.sha256` → `OK`

### Installed-artifact demonstrations (packaged release binary in `/tmp` paths with spaces)

- Fresh extraction: `/tmp/Vestigium Installed Demo.GMsDhy/vestigium-0.1.0-linux-x86_64/vestigium`
  - `vestigium --version` → `vestigium 0.1.0`
  - Full init → source (0) → target (127, `MISSING_EXECUTABLE:rsync`) → compare (1 finding / 3 non-findings) → propose → repaired (0) → verify: **PASS**, `build-command`, hosted badge **NO**.
  - Final report: `/tmp/Vestigium Installed Demo.GMsDhy/evidence with spaces/final/report.html`
- Intentionally rejected case: repaired build exits 0 but produces an empty `site/dist` (`declared_output_file_count=0`):
  - `vestigium verify ...` exit **4**
  - `Verification: FAIL`
  - `[FAIL] declared_outputs_present: a declared output is missing or empty; an empty output directory cannot earn a repair`
  - `[FAIL] outputs_equivalent: repaired declared output 'site/dist' is empty (file_count=0)`
  - Report: `/tmp/Vestigium Installed Demo.GMsDhy/reject evidence/final/report.html`
- Self-contained offline report check (both final reports): no `<script`, `<link`, `<iframe`, `src=`, `@import`, `url(` or `http(s)://`; no fresh temp path, `/home/shiva` path or `ghp_` marker.

## Limitations (known, honest)

- The demo’s target is an **emulation** via a controlled temporary PATH. No system package was removed. Because the restricted PATH omits `dpkg-query`, the demo’s target package state is `unknown`; the report says so rather than claiming package absence.
- **Undertow import** is contract-tested against a synthetic fixture only; no live Undertow v1 export was inspected.
- `verify` covers build-command evidence and declared outputs; it never verifies an actual GitHub Actions workflow run (`workflow_verification: not-performed`). Hosted-runner badge depends on GitHub environment indicators, not cryptographic attestation, and is blocked for emulation/local/imported/synthetic/operator-only assertions.
- v1 supports one repository, one job, one old/new Linux image pair and one patch revision. Matrix, reusable, container and service jobs, expression/list runner labels, fleet aggregation, PR creation and automatic package installation are out of scope.
- The closed patch allowlist is `rsync`, `jq`, `python3`, `python3-pip`; target recommendations are limited to Ubuntu 20.04/22.04/24.04/26.04. `jq`/python3-pip are in Ubuntu `universe` and require that configured apt component.
- Report hashes detect accidental mixups; they do not authenticate imported evidence.
- No real two-disposable-image or hosted Actions run has been performed here; this is a prerequisite before offering a paid pilot.

## Pending choice

The three numbered choices were implemented with the brief’s recommended defaults because this session runs in auto mode (interactive question tool disabled). **Roshan should confirm or override:**

1. Choice 1: standalone CLI with optional Undertow import (recommended/implemented) vs Undertow subcommand.
2. Choice 2: explicit workflow setup step default (recommended/implemented) vs managed-image prerequisite default (`--fix image` already implemented).
3. Choice 3: exact output checksums default (recommended/implemented) vs explicit normalized output manifest (named `--output-exclude` is already implemented).

Also pending: a real Undertow v1 export sample and a real clean-checkout/two-image run.

## Next command

```bash
cd /home/shiva/savent && make bootstrap && make check && make demo && make package
```

Then read the generated report path printed by `make demo`, or review the committed synthetic example at `examples/customer-report/report.html`.
