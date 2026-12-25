# Changelog

All notable changes to Vestigium are recorded here. The format follows Keep a Changelog conventions and versions follow Semantic Versioning.

## [0.1.0] - 2026-12-25

### Added

- Standalone Rust CLI `vestigium` with commands `init`, `capture`, `compare`, `propose`, `verify` and `import-undertow`.
- One-based workflow step resolution using `yaml-rust2` source locations; sample workflow with checkout, setup-node, configure-pages and build steps.
- Refusals for matrices, reusable workflow calls/reusable `on.workflow_call`, container jobs, services, expression/list runner labels, duplicate keys, YAML anchors/aliases and deploy/publish selections.
- Versioned JSON contracts: `vestigium.config.v1`, `vestigium.run.v1`, `vestigium.findings.v1`, `vestigium.manifest.v1`; documented in `docs/schema.md`.
- Portable capture with argv-array execution, process-group cancellation (SIGINT/SIGTERM), 256 KiB per-stream output bound, real exit-code propagation, repository/build-input digests, declared-output SHA-256 checks, and fixed diagnostic codes.
- Tool inventory for the closed allowlist `rsync`, `jq`, `python3`, `pip3`: PATH resolution, Debian-family `dpkg-query` package ownership, off-PATH binary detection via `dpkg-query -L` (path not stored), version extraction and `python3 -m pip` module probing.
- Pure comparison rules distinguishing missing executable, PATH mismatch, interpreter/launcher mismatch, output mismatch, empty output, dirty/unknown baseline, changed command, mislabeled target and incomplete evidence. Probed-but-unused tools appear as non-findings.
- Minimal line-based workflow patch generator: changes only the literal `runs-on` label and inserts one allowlisted setup step (or emits `image-recipe.sh` in `--fix image` mode). Preserves comments, indentation and line endings; generates a unified diff; validates with `git apply --check` in a clean temporary copy; reparses and asserts only intended steps changed; second proposal is empty.
- Manual-only `manual-verify.yml` under the report directory: `workflow_dispatch`, `contents: read`, `persist-credentials: false`, no Pages publishing, no secret expressions, explicit setup and build commands.
- Verification with checks for roles, source pass, target fail, repaired pass, rule-consistent target diagnostics, clean equal revisions, common build-input digest, same command, compatible job/step, equal known target/repaired image identity, complete captures, non-empty equivalent outputs, declared-only patch, repaired workflow hash, setup delta, and manual workflow presence.
- Explicit verification levels `build-command` vs `hosted-runner`; hosted badge gated off for emulation, local/unknown runner kinds, imported evidence, synthetic data, missing image identity and operator-only runner-kind claims. `workflow_verification` remains `not-performed`.
- Self-contained offline HTML report (maud autoescaping, inline CSS, CSP, print layout) with top summary, status table, command evidence, findings, numbered patch, output comparison, exclusions, unknowns, copyable commands and rollback steps. Staged atomic report directory writes; preserves unrelated user files and refuses foreign non-empty directories.
- Redacted command argv and no raw stderr/raw paths in default records; opt-in local `--raw-logs`; seeded fake-secret report tests.
- Undertow v1 import adapter and contract fixture `fixtures/undertow-export-v1.json`: successful exec events become execution evidence, failed file opens are clues only, `ext:` digests are opaque, raw paths are not collected, blocked/truncated exports are incomplete with recovery guidance, imported evidence is marked not independently authenticated.
- Makefile targets `bootstrap`, `test`, `demo`, `check`, `package`, `clean`; demo uses controlled temp executable directories with a copied real `rsync` binary and never alters system packages.
- Package script building `dist/vestigium-0.1.0-linux-x86_64.tar.gz`, unpacked directory, and SHA-256 checksum files.
- Documentation: `README.md`, `docs/schema.md`, `docs/decisions.md`, `docs/pilot.md`, `STATUS.md`, `THIRD_PARTY.md`, `plan.md`.

### Known limitations

- Undertow v1 import has been tested only against a synthetic contract fixture, not a live Undertow export.
- Verification covers build-command evidence; actual GitHub Actions workflow execution is not verified.
- The demo’s controlled-PATH target is an emulation; `dpkg-query` is absent from the restricted PATH so package ownership is visibly unknown.
- v1 handles one repository, one job, one old/new Linux image pair and one patch revision; no fleet aggregation, PR creation, automatic installation or publishing.
- Hosted-runner classification relies on GitHub environment indicators, not cryptographic attestation.
- `site/dist` is the default declared output directory; repositories with a different output must pass `--output-dir`.
