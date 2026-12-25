# Vestigium decisions

- **Date:** 2026-12-25
- **Product owner:** Roshan
- **Implementer:** Kimi Code
- **Environment:** Ubuntu 24.04.4 LTS under WSL2 on x86_64, 16 GB RAM, CPU only; Rust 1.99.0 / Cargo 1.99.0; `git 2.43.0`; `rsync 3.2.8`; `python3 3.12.3`.

Roshan asked to decide routine engineering matters independently and to surface material choices. This session ran in auto mode, where the harness explicitly disallows the interactive question tool. The three numbered product choices therefore use the brief’s recommended defaults and are **pending Roshan’s confirmation**. Each is isolated so an alternative can be selected without rewriting the core library.

---

## D-001 — Choice 1: standalone CLI with optional Undertow import (not an Undertow subcommand)

- **Date:** 2026-12-25
- **Owner:** Roshan (implemented using recommended default)
- **Status:** Implemented; pending product-owner confirmation
- **Decision:** Ship `vestigium` as a standalone Rust CLI. Integrate Undertow through `vestigium import-undertow <export.json>` and `vestigium capture --from-undertow <export.json>`. Keep the core records/rules library independent of both the CLI and Undertow.
- **Alternatives considered:**
  1. Standalone CLI with optional Undertow import (chosen).
  2. An Undertow subcommand that relies on Undertow’s tracing runtime to produce records.
- **Criteria:** runner prerequisites, deployment flexibility, failure isolation, packaging cost.
- **Reason:** Requiring Undertow/ptrace on GitHub-hosted or locked-down runners would make the product fail exactly where target evidence is hardest to gather. Standalone capture only needs a normal process execution, `git`, and optional `dpkg-query`; Undertow remains an optional evidence adapter.
- **Downside / extra packaging cost:** Two interfaces to document and package (the binary plus the Undertow v1 adapter/contract), and the adapter must be re-verified against a real Undertow export. Users who want one tool need to know both entry points.
- **What would change the mind:** Undertow becomes the mandatory distribution channel for every user and already provides portable, permitted tracing on runners. Then an Undertow subcommand could remove the standalone packaging step.
- **Reversal cost:** Low for the core; the CLI command can be renamed or wrapped. The Undertow contract tests live in `tests/undertow.rs` and the mapping in `src/capture/undertow.rs`.

## D-002 — Choice 2: explicit workflow setup step is the default; managed image is the alternate mode

- **Date:** 2026-12-25
- **Owner:** Roshan (implemented using recommended default)
- **Status:** Implemented; pending product-owner confirmation
- **Decision:** `vestigium propose` defaults to `workflow-setup-step`: change only the selected literal `runs-on` label and insert one fixed allowlisted setup block before the selected build step. `--fix image` (`image-prerequisite`) changes only the runner label and writes a reviewed `image-recipe.sh` fragment into the report directory instead of inserting a package step.
- **Alternatives considered:**
  1. Explicit workflow setup step (chosen default).
  2. Prerequisite baked into a managed target image.
- **Criteria (same for both):**

  | Criterion | Workflow setup step | Managed image prerequisite |
  | --- | --- | --- |
  | Reviewability | Diff is local to one job; reviewer sees exact package and apt flags | Recipe is reviewed separately; workflow diff only changes the label |
  | Repeated installation time | Paid on every job run (apt update + install) | Paid once at image build; faster jobs |
  | Privilege / infrastructure | Workflow has `sudo`; no image registry/build rights | Requires building/publishing a shared image and controlling its contents |
  | Blast radius | One job | Every job using that image |

- **Reason:** For one GitHub-hosted job, the workflow setup step is the smallest diff a platform lead can review and test. It avoids needing image build privileges or a registry. The slower repeated install is an accepted tradeoff; if repeated installation time or immutable-image policy matters more, `--fix image` produces the recipe fragment plus the target-label change.
- **Downside:** Workflow setup time is repeated on each run, and a shared/managed image would be cleaner for many jobs. Also adding the setup step shifts the one-based build step index (4 → 5), documented in README.
- **What would change the mind:** Managed image already exists and is the required deployment mechanism, or repeated apt installation time dominates the job.
- **Reversal cost:** Low for the proposal mode (CLI flag); the generated report/manual workflow paths already support both.

## D-003 — Choice 3: exact output checksums by default; named exclusions only

- **Date:** 2026-12-25
- **Owner:** Roshan (implemented using recommended default)
- **Status:** Implemented; pending product-owner confirmation
- **Decision:** Compare declared outputs by exact relative path, size and SHA-256. The default has no exclusions. Optional `--output-exclude <glob>` entries at `init` are applied only to declared outputs, and every configured/matched exclusion is displayed in the report. No automatic timestamp normalization is performed.
- **Alternatives considered:**
  1. Exact byte equality (chosen default for the first fixture).
  2. An explicit output manifest with normalized volatile fields.
- **Criteria:** correctness for a static site, reviewability, ability to detect accidental changes.
- **Reason:** The first fixture has no volatile fields, so exact checksums are the strongest and simplest contract. A build that embeds a timestamp or content hash could justify a narrower contract, but then the operator must name the field/exclusion explicitly so the report cannot silently hide output drift.
- **Downside:** A site that includes build timestamps will fail exact comparison until the operator defines an exclusion or output manifest.
- **What would change the mind:** Real customer output contains named volatile files (for example `version.json` with a timestamp); add a manifest adapter and show each normalized field in the report.
- **Reversal cost:** Low–medium; config `output_excludes` already exists, and normalization would be added in `capture::check_outputs` plus report/schema docs.
- **Evidence of behavior:** `tests/acceptance.rs::build_exits_zero_but_different_output_is_output_mismatch` and `empty_output_repair_is_rejected_even_when_build_exits_zero`; unit test `capture::tests::output_checks_hash_files_and_report_exclusions`.

---

## Engineering decisions

### D-004 — YAML parsing and editing: parse with locations, edit lines, never reserialize

- **Date:** 2026-12-25 · **Owner:** Roshan (implementation)
- **Alternatives:** (a) parse to a generic YAML value and dump it; (b) line-based edits using parser locations.
- **Decision:** Use `yaml-rust2` event parser/markers (`src/workflow/mod.rs`) to find the job, `runs-on` line and selected step anchor. Generate a unified diff from original and patched strings (`src/patch/mod.rs`); apply to a clean temporary copy with `git apply --check`, apply and reparse there.
- **Reason:** Reserialization would destroy comments, key order, quoting, indentation, line endings and unrelated jobs. The brief forbids that.
- **Reversal cost:** Medium; parser/editor functions are isolated in `workflow` and `patch`.
- **Refusals:** duplicate keys anywhere, anchors/aliases, multi-document YAML, ambiguous `runs-on` line, ambiguous step anchor, non-one-to-one diff. Evidence: `tests/workflow` unit tests and `patch::tests`.

### D-005 — Capture only explicit argv; no shell interpretation of workflow YAML

- **Date:** 2026-12-25 · **Owner:** Roshan (implementation)
- **Alternatives:** execute the selected workflow `run` string through a shell automatically vs require the operator’s explicit argv.
- **Decision:** `vestigium capture ... -- <argv>` executes only what the operator passed. Vestigium never runs a command read from workflow YAML.
- **Reason:** Keeps the tool from turning into a workflow executor, prevents accidental deployments/publish steps, and makes the command fingerprint explicit.
- **Reversal cost:** Low; `capture::capture_command` receives argv.
- **Consequences:** `init` resolves and displays the workflow step/command; `capture` uses the operator-supplied command.

### D-006 — Process supervision, bounded output, cancellation, raw logs

- **Date:** 2026-12-25 · **Owner:** Roshan (implementation)
- **Decision:** Spawn the build in its own process group (`process_group(0)`), install SIGINT/SIGTERM handlers at CLI startup, poll and terminate the group with SIGTERM then SIGKILL after 2 seconds. Retain the real child exit code/signal (128+signal for CLI exit). Read stdout/stderr on threads capped at 256 KiB per stream. Never embed raw stdout/stderr in the run record. `--raw-logs` writes `<out>.raw.log` locally, whose basename is recorded.
- **Reason:** Meets cancellation, bounded-output and privacy requirements; avoids deadlocks with piped output.
- **Reversal cost:** Low–medium.
- **Evidence:** `tests/acceptance.rs::cancelled_child_terminates_and_is_recorded_as_cancelled`, `capture_redacts_command_arguments_and_raw_logs_are_opt_in`, `capture::tests::diagnostics_use_fixed_codes_not_raw_log_text`.

### D-007 — Build input digest and tracked-change policy

- **Date:** 2026-12-25 · **Owner:** Roshan (implementation)
- **Decision:** `build_input_digest` hashes tracked plus untracked non-ignored files from `git ls-files -z --cached --others --exclude-standard`, excluding `.git/`, `.vestigium/`, `target/`, the selected workflow path, declared output dirs, the output record and raw log. Tracked-change status comes from `git status --porcelain --untracked-files=no` (`clean`/`dirty`/`unknown`). The workflow is deliberately excluded from the digest because the candidate patch changes it; workflow identity is checked via SHA-256 and patch metadata instead.
- **Alternatives:** hash only commit hash; hash entire worktree including workflow.
- **Reason:** Same-commit clean captures must share a digest even though the workflow is patched; untracked non-ignored build inputs still affect the digest. Dirty or unknown tracked status is refused by compare/verify.
- **Reversal cost:** Low–medium; digest logic is in `capture::build_input_digest`.
- **Consequence / limitation:** Generated output files should be gitignored or declared as outputs; otherwise a previous output JSON could affect a later digest. The demo fixture gitignores `.vestigium/` and `site/dist/`.

### D-008 — Package/tool allowlist and no automatic installation

- **Date:** 2026-12-25 · **Owner:** Roshan (implementation)
- **Decision:** Probe and recommend only `rsync`, `jq`, `python3`/`python3-pip` (`src/inventory/mod.rs`). Never execute `apt-get` or install anything from Vestigium. The CLI only emits reviewed text. `python3 -m pip` working with a missing `pip3` launcher produces a non-patchable `RM-INTERPRETER-MISMATCH`, not a system Python change.
- **Reason:** Prevents arbitrary package installation and command injection from captured strings; package names in generated shell commands come only from the compile-time allowlist.
- **Reversal cost:** Low; extend `TOOL_SPECS` and add tests.
- **Evidence:** `inventory::tests::allowlist_is_closed`, `rules::tests::missing_pip_launcher_but_working_module_is_not_auto_patchable`.

### D-009 — Report rendering: maud autoescaping, no scripts/external requests, staged atomic directory

- **Date:** 2026-12-25 · **Owner:** Roshan (implementation)
- **Alternatives:** Askama templates vs maud; raw string HTML.
- **Decision:** Use `maud` 0.28 (`Html`/autoescaping), inline static CSS, CSP `default-src 'none'; style-src 'unsafe-inline'`, no JavaScript/images/fonts/links to external domains. Build report files in a temporary staging directory and rename into place for new directories; for existing Vestigium report directories, atomically update managed files with `manifest.json` last, preserving unrelated user files; refuse non-Vestigium non-empty directories.
- **Reason:** The report is a trust artifact; untrusted workflow names/log-derived text must not become HTML or trigger network requests. Staging prevents partial report directories.
- **Reversal cost:** Low–medium; template is in `src/report/mod.rs`.
- **Evidence:** `tests/report_security.rs`, `report::tests::*`, `results` in smoke test.

### D-010 — Redaction and provenance

- **Date:** 2026-12-25 · **Owner:** Roshan (implementation)
- **Decision:** Store basenames only for executables/imported tools. Store command `redacted_argv` (absolute paths → `<redacted-path>`, URLs → `<redacted-url>`, secret-like assignments/tokens → `<redacted>`) plus a fingerprint of the real normalized argv. Store only fixed diagnostic messages. Imported Undertow evidence has `authenticated: false`, `raw_paths_collected: false`; failed file opens are counted as clues, `ext:` digests are counted as opaque and never matched. Record `evidence_origin` maps on records, environments and tool entries.
- **Reason:** Makes default records and reports safe to share, while still comparing commands reproducibly via fingerprint.
- **Downside:** Redacted argv hides values such as paths/tokens in the report; an operator who needs the raw command must consult their own shell history. Fingerprint cannot be reversed to the original command.
- **Reversal cost:** Low; `util::redact_token` / `redact_argv`.

### D-011 — Exit codes and JSON output

- **Date:** 2026-12-25 · **Owner:** Roshan (implementation)
- **Decision:** Clap usage errors 2; unsupported/incomplete/refused compare or propose input 3; verification failure 4; success 0; capture propagates the build status. `--json` writes JSON to stdout; progress/errors on stderr; Clap color forced off. Failed verification still writes the final report (with failed checks) then exits 4.
- **Reason:** Matches the brief’s automation contract and lets a CI wrapper distinguish a build failure from a Vestigium failure.
- **Reversal cost:** Low–medium; codes are in `src/error.rs` and tests assert them.

### D-012 — Verification and hosted-runner badge gates

- **Date:** 2026-12-25 · **Owner:** Roshan (implementation)
- **Decision:** Verification requires role correctness, source pass, target fail, repaired pass, target failure matching a declared rule, clean equal git revisions, common build input digest, same command fingerprint, compatible workflow path/job/step, equal known image identifier and runner kind on target/repaired, complete captures, non-empty equivalent outputs, declared-only patch, repaired workflow hash equal to source baseline or declared patched hash, setup delta for every allowlisted tool, and a manual verification workflow in the report directory.
- **Verification levels:** `build-command` vs `hosted-runner`. `hosted-runner` badge requires all checks plus target/repaired `runner_kind == "github-hosted"`, non-imported, non-synthetic records, known equal image identifiers. Operator-set `VESTIGIUM_RUNNER_KIND=github-hosted` alone is ignored unless GitHub’s own indicators (`GITHUB_ACTIONS=true`, `RUNNER_ENVIRONMENT=github-hosted`, non-empty `GITHUB_RUN_ID`, `ImageOS`, `ImageVersion`) are present. Imported and synthetic records are never eligible. `workflow_verification` is always `not-performed` by `verify`; a real Actions run needs separate approval.
- **Bundle rule:** If the candidate declares more than one tool/package, `bundle_only: true`, findings are not promoted to `confirmed-on-target`, and the report states bundle success only.
- **Alternatives:** trust `VESTIGIUM_RUNNER_KIND` directly; treat any repaired exit 0 as verified.
- **Reason:** Prevents operator assertion, emulation, missing artifact checks and changed inputs from earning a stronger claim than the evidence supports.
- **Reversal cost:** Medium; gates live in `src/verify/mod.rs` and would require updating tests and report language.

### D-013 — Undertow v1 import: fixture contract, explicit real-sample gap

- **Date:** 2026-12-25 · **Owner:** Roshan (implementation)
- **Alternatives:** block Undertow import until a real sample is available vs implement adapter + contract fixture + manual validation path.
- **Decision:** Implement the importer against the documented `undertow.export.v1` contract in `fixtures/undertow-export-v1.json`; test mapping in `tests/undertow.rs`; keep raw path collection off; mark every imported record `authenticated: false`; attach local `.vestigium/config.json` workflow identity when present. If a real export differs, pin its schema in a new contract test before changing mapping.
- **Reason:** The brief requires import support, but no live Undertow installation was available in this environment. This satisfies “implement adapter, contract tests and exact manual verification path” without claiming a real integration was exercised.
- **Downside / risk:** The exact field names of a real Undertow v1 export have not been inspected here. The README documents the expected fields and the exact manual verification steps. If a real export differs, mapping must be revised.
- **Reversal cost:** Low–medium; mapping is isolated in `src/capture/undertow.rs`.

### D-014 — Manual verification workflow is generated separately, read-only

- **Date:** 2026-12-25 · **Owner:** Roshan (implementation)
- **Decision:** `propose` writes `manual-verify.yml` under the migration report directory (never `.github/workflows/`). It uses `workflow_dispatch` only, `permissions: contents: read`, `persist-credentials: false`, no `secrets.` usage, excludes Pages publishing/configuration actions, and includes the explicit allowlisted setup + selected build command. Reports and README state a real Actions run needs separate approval.
- **Alternatives:** add an active workflow or a deploy job; rejected because it could publish or consume secrets.
- **Reversal cost:** Low.

### D-015 — Commercial pilot frame (hypothesis, not demand)

- **Date:** 2026-12-25 · **Owner:** Roshan (product owner)
- **Decision:** Price hypothesis: $350 fixed for up to three related build jobs in one repository, one old/new Linux image pair, one patch revision; at 4 hours that is $87.50/hour gross before overhead. Record investigation/setup time. Free CLI solves one job; charge for hands-on migration and verification. In `docs/pilot.md`.
- **Alternatives:** subscription/fleet aggregation; rejected for now until repeat demand exists.
- **Evidence status:** No customer has paid and no paid demand is claimed. Prices are experiments; sending and billing remain manual.
- **Reversal cost:** Zero for software; commercial framing is documentation only.

---

## Pending product-owner choices (for Roshan)

1. **Choice 1:** Confirm standalone CLI + optional Undertow import (default) or request an Undertow subcommand.
2. **Choice 2:** Confirm workflow setup step default (default) or make managed-image prerequisite the default.
3. **Choice 3:** Confirm exact checksums default (default) or request normalized output manifests.
4. **Real Undertow sample:** Provide a real Undertow v1 export to validate/replace the synthetic contract fixture.
5. **Real image evidence:** Run the build-only command on two disposable images and a clean-checkout patched workflow; keep container/hosted evidence separate.

To change a choice, update the corresponding acceptance test first, then switch the default in `src/cli/mod.rs` or `src/rules/mod.rs`/`src/patch/mod.rs` and update this file and `STATUS.md`.
