# Vestigium

**Trace the build. Prove the move.**

Vestigium is a local Rust CLI that helps a platform engineer migrate **one GitHub Actions Linux build job** to a new runner. It captures the same build on a source runner and a target runner, compares versioned evidence, proposes the smallest reviewable workflow patch, verifies a repaired capture against exact output checksums, and writes a self-contained offline report.

> **v0.1.0 status:** Linux x86_64 binary · 61 automated tests passing · synthetic example report included. No customer has paid; the $350 pilot is a hypothesis. See [STATUS.md](STATUS.md).

**Explore:** [Landing page](https://ravaniroshan.github.io/vestigium/) · [Run the demo](#first-run) · [Example report](https://ravaniroshan.github.io/vestigium/showcase/report.html) · [Data schema](docs/schema.md) · [Architecture decisions](docs/decisions.md) · [Pilot offer](docs/pilot.md) · [Marketing funnel](docs/marketing/funnel.md)

## Why Vestigium

A runner migration can fail in four very different ways: a binary is missing, the package is installed but `PATH` differs, an interpreter/launcher is wrong, or the build exits `0` but produces a different site. Vestigium keeps those cases separate instead of blaming the first scary log line.

It answers three questions:

1. **What changed?** Source and target records show command, exit code, resolved tools, package evidence, runner identity and output hashes.
2. **What is the smallest safe patch?** A line-based unified diff changes only the literal `runs-on` label and one allowlisted setup step before the selected build step. It is checked with `git apply --check` in a clean temporary copy and never edits your working tree.
3. **Did the repair actually work?** `verify` requires source pass, target failure consistent with the rule, repaired pass, common inputs/command/image, non-empty equivalent outputs, and a setup delta tied to the patch SHA-256.

The core journey:

```text
vestigium init --workflow .github/workflows/pages.yml --job deploy --step 4
vestigium capture --role source --out old.json -- bash site/build.sh
vestigium capture --role target --out new.json -- bash site/build.sh
vestigium compare old.json new.json --out migration
vestigium propose migration --target ubuntu-26.04 --out candidate.patch
# After reviewing and testing the proposed setup on a disposable target
vestigium capture --role repaired --out fixed.json -- bash site/build.sh
vestigium verify migration fixed.json --patch candidate.patch --out final
```

### Who it is for

- Platform, DevOps and build engineers moving a GitHub Actions Linux job from one Ubuntu/Linux runner image to another.
- Teams that want a reviewable workflow diff plus an offline evidence report before changing a build job.
- Operators who can run a build-only command on a controlled target environment and approve any real Actions run separately.

It is intentionally not a fleet manager, workflow executor or deployment tool. See [Supported versions and scope](#supported-versions-and-scope-v1).

## What is delivered, and what is not claimed

- **The software ships locally.** It builds as a Linux x86_64 `vestigium` binary; reports are static offline HTML.
- **External integration:** the Undertow v1 importer is implemented and contract-tested against a checked-in fixture. A live Undertow installation was not available here, so it has not been exercised against a real export. The exact manual verification path is below.
- **Customer demand:** no customer has been contacted and no payment has been received. The $350 price is a hypothesis in `docs/pilot.md`.

Complete verification data, limitations and the next command are kept in `STATUS.md`.

## Prerequisites and environment

Developed and tested on:

| Item | Observed value / requirement |
| --- | --- |
| OS | Ubuntu 24.04.4 LTS under WSL2 (`Linux ... 6.18.58.1-microsoft-standard-WSL2 x86_64`) |
| Build toolchain | Rust 1.85 or newer; verified with `rustc 1.99.0` and `cargo 1.99.0` |
| Architecture | Linux x86_64 for the packaged binary |
| Runtime helpers | `git`, `bash`, `mkdir`; `rsync` and `python3` for the demo |
| Package probes | `dpkg-query` on Debian-family targets (Ubuntu/Debian). On other systems or when it is absent, package ownership stays visibly `unknown`. |
| Paid services / hardware | None required |

Nothing is installed automatically by Vestigium. `make bootstrap` fetches locked Rust dependencies once; after that tests and the demo run offline.

## First run

```bash
make bootstrap     # cargo fetch --locked (network is needed only here)
make check         # fmt + clippy + offline tests + end-to-end smoke
make demo          # fresh local emulation demo; prints the report path and plain-text diff
```

Plain equivalents for every target:

| Make target | What it does | Plain command |
| --- | --- | --- |
| `make bootstrap` | Fetch locked Rust dependencies | `cargo fetch --locked` |
| `make test` | Offline test suite | `cargo test --locked --offline` |
| `make demo` | Fresh rsync emulation demo | `cargo build --locked --offline && bash scripts/demo.sh` |
| `make check` | Format, lint, tests and smoke | `cargo fmt --check && cargo clippy --locked --offline --all-targets -- -D warnings && cargo test --locked --offline && bash scripts/e2e-smoke.sh` |
| `make package` | Linux x86_64 tarball and checksums | `bash scripts/package.sh` (runs `cargo build --release --locked --offline`) |
| `make clean` | Remove generated build/demo/package data | `rm -rf target dist demo-out` |

`make demo` uses only controlled temporary executable directories. It copies a real `rsync` binary into a temp bin directory for the source and repaired runs and omits the `rsync` entry for the target run. It never removes a system package. The demo is explicitly labelled as an emulation in the run records (`VESTIGIUM_RUNNER_KIND=emulated`, `VESTIGIUM_IMAGE_ID=emulated:ubuntu-24.04`, `VESTIGIUM_SYNTHETIC=1`) and in the report.

Observed demo outcome (from `make demo`):

```text
Captured source run ...: exit=0, duration=70ms, role=source
Captured target run ...: exit=127, duration=29ms, role=target
Selected diagnostics: MISSING_EXECUTABLE:rsync
Comparison verdict: migration-candidate
Findings: 1
Non-findings: 3
  - RM-MISSING-EXECUTABLE [suspected]: Source run exited 0 and resolved 'rsync' on PATH. Target run exited 127 and emitted MISSING_EXECUTABLE for 'rsync'; the target executable probe did not resolve it. Target package state: package 'rsync' ownership is unknown (dpkg-query was unavailable or could not identify it).
...
Verification: PASS
Verification level: build-command
Hosted-runner badge: NO (build-command evidence only)
```

The demo’s plain-text diff is:

```diff
diff --git a/.github/workflows/pages.yml b/.github/workflows/pages.yml
--- a/.github/workflows/pages.yml
+++ b/.github/workflows/pages.yml
@@ -11,7 +11,7 @@
 
 jobs:
   deploy:
-    runs-on: ubuntu-22.04
+    runs-on: ubuntu-26.04
     steps:
       - name: Checkout
         uses: actions/checkout@v4
@@ -21,5 +21,9 @@
           node-version: 20
       - name: Configure Pages
         uses: actions/configure-pages@v5
+      - name: Ensure rsync is available
+        run: |
+          sudo apt-get update
+          sudo apt-get install -y --no-install-recommends rsync
       - name: Build site
         run: bash site/build.sh
```

## Real input example

`examples/static-site/.github/workflows/pages.yml` is the four-step sample. Step 4 is the build step:

```yaml
name: Deploy static site

on:
  push:
    branches: [main]

permissions:
  contents: read
  pages: write
  id-token: write

jobs:
  deploy:
    runs-on: ubuntu-22.04
    steps:
      - name: Checkout
        uses: actions/checkout@v4
      - name: Setup Node
        uses: actions/setup-node@v4
        with:
          node-version: 20
      - name: Configure Pages
        uses: actions/configure-pages@v5
      - name: Build site
        run: bash site/build.sh
```

The build script uses `rsync` to copy two static files:

```bash
#!/usr/bin/env bash
set -euo pipefail

# Tiny static-site build. The only non-coreutils tool is rsync.
src="${VESTIGIUM_SITE_SRC:-site/src}"
out="${VESTIGIUM_SITE_OUT:-site/dist}"
mkdir -p "$out"
rsync -a --delete "$src/" "$out"/
```

### Walkthrough on your own repository

1. `vestigium init --workflow .github/workflows/pages.yml --job deploy --step 4`
   - Parses YAML with source locations.
   - Prints the resolved step name and command **before** saving `.vestigium/config.json`.
   - Step numbering is one-based. For the sample: `step 4 (1-based): Build site — bash site/build.sh`.
   - Default declared output directory is `site/dist`; pass `--output-dir <relative-dir>` (repeatable) and `--output-exclude <relative-glob>` (repeatable) to change it.
2. Commit or stash tracked changes, check out the same commit on the source and target images, then run:
   ```bash
   vestigium capture --role source --out old.json -- bash site/build.sh
   vestigium capture --role target --out new.json -- bash site/build.sh
   ```
   `capture` returns the build’s exit status (for example target exit 127 in the demo). It records internal write errors separately and never truncates an existing output file on a failed write.
3. `vestigium compare old.json new.json --out migration`
   - Writes `migration/manifest.json`, `migration/findings.json`, `migration/report.html`.
   - Exits `3` when the comparison is incomplete or refused (dirty revision, changed command, mislabeled target, missing output, unknown failure).
4. `vestigium propose migration --target ubuntu-26.04 --out candidate.patch`
   - Default mode inserts an allowlisted setup step before the selected build step and changes the literal `runs-on` label.
   - `--fix image` changes only the runner label and writes a reviewed `image-recipe.sh` fragment in the migration report directory instead of inserting a package step.
   - Never edits your working tree. Validates the diff with `git apply --check` in a clean temporary copy, applies it there, reparses, and asserts only the intended step/label changed.
   - Writes the manual-only workflow to `migration/manual-verify.yml`, separate from `.github/workflows/`.
5. After reviewing the patch and testing it on a disposable target checkout:
   ```bash
   vestigium capture --role repaired --out fixed.json -- bash site/build.sh
   vestigium verify migration fixed.json --patch candidate.patch --out final
   ```
   If you initialized Vestigium on the patched checkout, the added setup step shifts the build step from 4 to 5; select the build step by its resolved name or run `vestigium init --workflow .github/workflows/pages.yml --job deploy --step 5`.

### Exit codes

| Code | Meaning |
| --- | --- |
| `0` | Command succeeded. `compare` may still report findings; `verify` means verification passed. |
| `2` | CLI usage error (bad/missing arguments, unsafe output directory). |
| `3` | Unsupported or incomplete comparison/import/patch input (for example matrix YAML, baseline mismatch, missing dpkg evidence, blocked tracer, unreviewable PATH mismatch). |
| `4` | Verification failed (stale patch, dirty revision, changed command, empty/mismatched output, missing setup delta, etc.). |
| build exit code | `capture` (and `import-undertow` when complete) propagates the captured build exit status; `130`/`143` for cancelled children. |

`--json` prints machine-readable JSON to stdout with no terminal color. Progress and error/next-command messages go to stderr.

## How the evidence model works

Vestigium keeps three ideas separate:

| Concept | Where it appears | Meaning |
| --- | --- | --- |
| Observed fact | `observed_fact`, diagnostics, tool inventory | Directly captured: exit 127, `rsync` not resolved on PATH, package not found, output hashes differ, file count 0. |
| Suspected incompatibility | finding state `suspected` | Source passed and target failed consistently with a missing allowlisted tool, but no repaired run has passed yet. |
| Confirmed on target | finding state `confirmed-on-target` | After `verify`: source pass, target failure consistent with the rule, repaired pass, same build inputs/command/image, equivalent non-empty outputs, and a recorded setup delta tied to the candidate patch. |

States are `observed`, `suspected`, `confirmed-on-target`, `unresolved` and `unsupported`. Stable rule IDs include:

- `RM-MISSING-EXECUTABLE` — target failed and an allowlisted tool was not resolvable; patchable candidate.
- `RM-PATH-MISMATCH` — target failed, package is reported installed, but the executable did not resolve on PATH. Vestigium explains resolution first and refuses an automatic install patch.
- `RM-INTERPRETER-MISMATCH` — interpreter/module resolution issue, including the case where `python3 -m pip` works while only the `pip3` launcher is missing. No system Python change is prescribed.
- `RM-OUTPUT-MISMATCH` — both builds exit 0 but declared output checksums differ. No automatic patch.
- `RM-EMPTY-OUTPUT` — source/repaired output is empty; repair is rejected.
- `RM-BASELINE-MISMATCH`, `RM-DIRTY-REVISION`, `RM-UNKNOWN-TARGET-FAILURE`, `RM-INCOMPLETE-EVIDENCE`, `RM-CONTEXT-MISMATCH`, `RM-UNSUPPORTED-DEPENDENCY` — refusal/uncertainty paths.

A probed tool that was never implicated in the failure appears under `non_findings` as `TOOL_PROBED_NOT_USED`; it is never a confirmed dependency.

### Verification levels

- **`build-command`** — the checks above passed using captured build commands. The report explicitly says this is not an actual hosted-runner workflow run.
- **`hosted-runner`** (badge YES) — additionally both target and repaired records are non-synthetic, non-imported, captured with `runner_kind: "github-hosted"`, known equal image identifiers, and GitHub’s own hosted-runner indicators. Operator-set `VESTIGIUM_RUNNER_KIND=github-hosted` alone is ignored, and image emulation can never earn the badge.
- **`workflow_verification`** is `not-performed` in both cases. `verify` verifies the build command and output equivalence, not that GitHub ran the modified workflow. The manual workflow under the report directory is for an operator-approved Actions run.

If a candidate changes several fixes at once, verification sets `bundle_only: true` and reports bundle success only; individual dependencies are not claimed as isolated.

## Undertow v1 import

```bash
vestigium import-undertow export.json --role target --out new.json
# or:
vestigium capture --from-undertow export.json --role target --out new.json
```

This adapter is tested against the synthetic contract fixture `fixtures/undertow-export-v1.json`. It expects:

| Field | Meaning |
| --- | --- |
| `schema_version` | Must be `undertow.export.v1` |
| `run_id`, `timestamp`, `duration_ms`, `exit_code` | Run identity and result |
| `platform` | `os`, `os_version`, `os_pretty_name`, `architecture`, `image` |
| `repository` | Optional `revision`, `tracked_changes` |
| `command` | Executed argv (redacted for storage; fingerprinted) |
| `build_input_digest` | Optional baseline digest |
| `runner_kind`, `image_identifier` | Optional hint; imported records never earn hosted-runner badges |
| `events[]` | `type: "exec"` (`exe`, `argv`, `result`) and `type: "open"` (`path`, `result`) |
| `tracer.blocked`, `tracer.truncated`, `complete` | Completeness flags; blocked/truncated yields `capture.complete: false` and recovery guidance |
| `output_checks[]` | Optional declared output checks; without them artifact equivalence cannot be verified |
| `diagnostics[]` | Optional fixed diagnostic codes for allowlisted tools |
| `stdout`, `stderr` | Only written to `<out>.raw.log` when `--raw-logs` is passed |

Privacy and interpretation rules enforced by the importer:

- Successful `exec` events are evidence of execution (`executed_tools` and tool `resolved` via `imported:exec-event`).
- Failed `open` events are counted as clues only; they never produce a dependency finding.
- Paths using per-run `ext:` digests are counted as opaque and never matched across runs or assumed to identify a package.
- Raw paths are not collected. Only executable basenames and fixed diagnostic codes are stored.
- Imported evidence is marked `authenticated: false` and `raw_paths_collected: false`; the report says it is not independently authenticated.
- If `.vestigium/config.json` exists in the directory where you run the import, its workflow identity and selected step are attached so imported records can join `compare`.

**Real Undertow verification path (not yet exercised):**

1. On the exporting machine, run the Undertow v1 export for the build and copy the JSON to this machine.
2. Confirm `schema_version` is `undertow.export.v1` and inspect whether `output_checks` and `events` are present.
3. From the repository checkout after `vestigium init`, run:
   ```bash
   vestigium import-undertow export.json --role target --out new.json --raw-logs
   jq '{schema_version, run_id, exit_code, complete: .capture.complete, gaps: .capture.gaps, tools: [.tools[] | {tool, resolved}], executed_tools}' new.json
   ```
4. Confirm no raw paths appear in `new.json` (only basenames), a truncated export shows `capture.complete: false` and a recovery suggestion, and a failed file-open event did not create a finding.
5. Continue with `compare` and `verify` as usual. If a real export has additional fields, pin them in a new contract test before extending the mapping.

## Architecture

```text
               workflow YAML (read-only, never executed)
                                  |
                                  v
 +---------+    +------------+    +-------------+    +-----------+
 |  cli    |--->|  workflow  |--->|  evidence   |<---| inventory |
 | dispatch|    | yaml-rust2|    | v1 schemas  |    | PATH/dpkg |
 +----+----+    | locations  |    | RunRecord   |    | probes    |
      |         +------------+    | Finding     |    +-----------+
      |                           | Manifest    |
      |         +------------+    +------+------+
      +-------->|  capture   |           ^
      |         | argv-only  |           |
      |         | process grp|           |
      |         | bounded IO |           |
      |         | Undertow v1|           |
      |         +------------+           |
      |                                  |
      |         +------------+         |      +------------+    +---------+
      +-------->|   rules    |---------+----->|  propose   |--->|  patch  |
      |         | pure fn on |                |  compare   |    | diff +  |
      |         | records    |                +------------+    |git apply|
      |         |            |                                  +----+----+
      |         +------------+                                       |
      |                                                              v
      |         +------------+    +------------+               +----+----+
      +-------->|  verify    |--->|  report    |<--------------| manual  |
                | checks +   |    | maud HTML  |               | verify  |
                | delta      |    | atomic dir |               | yml     |
                +------------+    +------------+               +---------+
```

| Module | Responsibility |
| --- | --- |
| `src/cli` | Clap commands, stdout/stderr split, exit codes, JSON output |
| `src/workflow` | YAML event parsing with markers, location-aware job/step inspection, config schema, manual workflow text |
| `src/inventory` | Audited allowlist (rsync, jq, python3, pip3), PATH resolution, dpkg-query, version/interpreter probes |
| `src/capture` | Explicit argv execution, bounded output, process-group cancellation, output hashing, run record assembly, Undertow import |
| `src/evidence` | Versioned data contracts, schema constants, serde types |
| `src/rules` | Pure comparison rules from records to findings; no I/O |
| `src/patch` | Minimal line-based edits, unified diff, `git apply --check` validation, idempotence, manual workflow and image recipe |
| `src/verify` | Hash/schema checks, baseline/command/image/output/setup-delta checks, verification level and hosted badge gates |
| `src/report` | Offline HTML via maud autoescaping, print CSS, redaction, staged atomic report directory writes |
| `src/util` | SHA-256, UTC time, atomic writes, redaction, bounded probe execution, glob matching |

### One engineering concept: evidence is not inference

In `rules::compare_records`, the rule does not inspect stderr text or guess from a missing package name. It looks at data already recorded: source exit 0, target exit 127, target diagnostic code `MISSING_EXECUTABLE` for `rsync`, source tool resolved, target tool unresolved. That produces a **suspected** finding. Only `verify` can move it to **confirmed-on-target**, and only when the repaired run passes with the same command/input digest/image, non-empty equal outputs, and a setup delta for `rsync` tied to the patch’s SHA-256.

Call path for the core decision:

```text
cli::cmd_compare
  -> rules::compare_records(source, target, ...)
       -> Finding { rule_id: "RM-MISSING-EXECUTABLE", state: Suspected, patchable: true }
  -> report::render_report(...)
  -> report::write_report_dir(...)  // staging dir, atomic manifest last

cli::cmd_verify
  -> verify::verify(...)
       -> validate_declared_patch(...)
       -> outputs_equivalent(...)
       -> setup delta (rsync false -> true)
       -> VerificationSummary { verified, verification_level, actual_hosted_runner_badge }
  -> report::write_report_dir(...)
```

A tradeoff: a tool that is missing on **both** source and target is intentionally ignored unless the target failure names it; that avoids blaming unused tools, but means Vestigium will not discover an unexpressed optional dependency on its own. A failure with no allowlisted diagnostic returns exit `3` and asks for an Undertow export or raw local logs instead of inventing a fix.

**Optional prediction exercise for Roshan:** before running `make demo`, predict whether the target record’s `rsync` package state will be `false` or `null` in the controlled temp PATH. Why? Because the demo’s controlled PATH omits `dpkg-query`; the honest result is `null` with a visible uncertainty, not a fabricated “package not installed”. Run `make demo`, open `new.json`, and look at `tools[tool=rsync]`.

## Documentation map

| Document | Answers |
| --- | --- |
| [STATUS.md](STATUS.md) | What works now, exact test counts, limitations, pending decisions and next command |
| [docs/schema.md](docs/schema.md) | Versioned JSON contracts, report directory contents, hashes, exit codes |
| [docs/decisions.md](docs/decisions.md) | Product choices, alternatives, reasons and reversal costs |
| [docs/pilot.md](docs/pilot.md) | Proposed $350 pilot scope, delivery checklist, pricing experiment and outreach draft |
| [docs/marketing/funnel.md](docs/marketing/funnel.md) | Funnel stages, channel portfolio, cadence, scorecard and offer path |
| [docs/marketing/positioning.md](docs/marketing/positioning.md) | Positioning canvas: alternatives, unique attributes, beachhead and onlyness statement |
| [docs/marketing/message-house.md](docs/marketing/message-house.md) | Tagline, pillars, proof points and per-channel angles |
| [docs/marketing/channel-posts.md](docs/marketing/channel-posts.md) | Ready-to-post copy for Show HN, Reddit, LinkedIn and X |
| [docs/marketing/devto-blog-post.md](docs/marketing/devto-blog-post.md) | Full publish-ready dev.to tutorial with front matter (rendered at [the site article](https://ravaniroshan.github.io/vestigium/blog/exit-0-isnt-proof.html)) |
| [docs/design.md](docs/design.md) | Landing-page design system, tokens and accessibility adjustments |
| [docs/marketing/outreach.md](docs/marketing/outreach.md) | Direct outreach templates, qualification checklist and objection handling |
| [docs/index.html](docs/index.html) | Static landing page (served by GitHub Pages) |
| [examples/customer-report/report.html](examples/customer-report/report.html) | Synthetic, visibly labelled example of the offline report |
| [CHANGELOG.md](CHANGELOG.md) | Release history |
| [THIRD_PARTY.md](THIRD_PARTY.md) | Asset and dependency license inventory |

## Supported versions and scope (v1)

- One job defined in one workflow file.
- One literal Linux `runs-on` scalar label (`ubuntu-*`, `debian-*`, or a label containing `linux`).
- Checkout, explicit setup actions, and one selected shell `run` build step (extra non-selected `run` steps are parsed but never executed by Vestigium).
- Unsupported and reported as such: matrix/strategy jobs, reusable workflow calls (`jobs.<id>.uses` and `on.workflow_call`), container jobs, service containers, list/expression-built runner labels, multi-document YAML, duplicate keys, YAML anchors/aliases, and selecting deploy/publish steps.
- Deployment and publishing steps are never executed or patched.
- Target recommendation allowlist: `ubuntu-20.04`, `ubuntu-22.04`, `ubuntu-24.04`, `ubuntu-26.04`; packages `rsync`, `jq`, `python3`, `python3-pip` (mapped from `rsync`, `jq`, `python3`, `pip3`). `jq` is in Ubuntu `universe` and needs that apt source component enabled; `rsync` and `python3` are in `main`.
- Output contract: exact SHA-256 checksums by default; named `--output-exclude` globs are shown in the report. No automatic normalization.
- Raw build logs: off by default; `--raw-logs` writes `<out>.raw.log` locally. Capture output is bounded at 262,144 bytes per stream in the shareable record.

### Install, package and uninstall

From a checkout, the shortest way to build and install is:

```bash
make package
# or: cargo build --release --locked --offline
./target/release/vestigium --version
```

`make package` creates `dist/vestigium-0.1.0-linux-x86_64.tar.gz` plus SHA-256 files. Release artifacts are also published at <https://github.com/RavaniRoshan/vestigium/releases>. To install from the tarball:

```bash
tar -xzf dist/vestigium-0.1.0-linux-x86_64.tar.gz
cd vestigium-0.1.0-linux-x86_64
./vestigium --version
install -m 0755 vestigium "$HOME/.local/bin/vestigium"   # or /usr/local/bin with sudo
```

Uninstall has no daemon or database to clean up:

```bash
rm -f "$HOME/.local/bin/vestigium"       # or /usr/local/bin/vestigium
# Optional per-repository cleanup:
rm -rf .vestigium migration final
```

Reports are standalone files and can be reviewed anywhere the binary runs (`vestigium verify` only reads the migration report, repaired record and patch).

## Troubleshooting

| Symptom | Cause | Next step |
| --- | --- | --- |
| `init` says step does not exist or is not a `run` step | `--step` is one-based and must point at the shell build step | Run `vestigium init --workflow <path> --job <id> --step <n>` with the build step index |
| `init` says matrix, reusable, container, services or expression-built `runs-on` is unsupported | Out of v1 scope | Select a job with one literal Linux runner label and no matrix/container/services |
| `capture` exits 127 with `MISSING_EXECUTABLE:rsync` | Target cannot resolve `rsync` | Inspect target’s PATH/package state; rerun with `--raw-logs` locally if needed |
| `compare` finding `RM-PATH-MISMATCH` and `propose` exits 3 | `dpkg-query` reports the package installed but the executable is not on PATH | Fix PATH resolution first; don’t install an already-installed package |
| `capture` gap `dpkg-query is unavailable in PATH; package ownership is unknown` | `/usr/bin` (or `dpkg-query`) is not in the captured PATH or host is non-Debian | Use a normal Debian/Ubuntu PATH, or accept the visible uncertainty; no package is installed automatically |
| `capture` gap `VESTIGIUM_RUNNER_KIND=github-hosted was ignored` | GitHub hosted-runner indicators were absent | On a real hosted runner `GITHUB_ACTIONS`, `RUNNER_ENVIRONMENT`, `GITHUB_RUN_ID`, `ImageOS`, `ImageVersion` are present; otherwise the result stays local/build-command only |
| `compare` exits 3 | Incomplete comparison: dirty/unknown revision, changed command, wrong roles, empty source output, unknown failure, incomplete import | Open `<out>/report.html`, read the refusal finding, fix evidence, recapture |
| `propose` exits 3 “cannot be auto-patched” | A blocking finding is PATH mismatch, output mismatch or interpreter-only issue | Resolve the finding manually; no unsafe patch was written |
| `propose` exits 3 “workflow … has changed since the source capture” | Stale anchor or modified workflow | Restore the captured baseline or rerun `init`/captures; rerun propose |
| `verify` exits 4 with `candidate_patch_integrity` fail | Patch is stale, edited, or from another migration | Rerun `vestigium propose` and verify with the new patch |
| `verify` exits 4 with `clean_revisions` fail | Tracked changes or unknown git revision in a record | Commit/stash changes, recapture source/target/repaired from the same commit |
| `verify` exits 4 with `declared_outputs_present` or `outputs_equivalent` fail | Build passed but produced no files or different files | Fix the build/output dir; do not call an empty output repaired |
| `verify` exits 4 with `same_command` fail | Repaired capture used a different argv | Use the same command as source/target |
| `git apply --check` fails inside propose | Patch generation/application is blocked by a changed or malformed workflow | Re-run `init` on the current workflow and recapture; check for duplicate keys |
| Report output dir rejected | Existing non-empty directory is not a Vestigium report | Choose a new empty `--out` directory; Vestigium preserves existing user files |
| A tool probe says `VERSION_PROBE_FAILED` | Executable resolved but `--version` produced no recognizable version | Check the tool installation; version is shown as unknown, not invented |
| Undertow import has `capture.complete: false` | Tracer blocked, export truncated, or export marked incomplete | Rerun export with tracing permitted/complete, or use direct `vestigium capture` on the target |

## Known limitations

- Vestigium never executes workflow YAML and does not verify that GitHub Actions itself runs the modified workflow; `workflow_verification` is `not-performed`.
- The demo’s controlled-PATH target is an emulation. Package ownership may be `unknown` because `dpkg-query` is absent from the restricted PATH; the report keeps that uncertainty visible rather than claiming an apt installation.
- The Undertow v1 mapping is contract-tested only against a synthetic fixture; real-world Undertow field variations were not available to inspect.
- Hosted-runner classification relies on GitHub’s environment indicators, not cryptographic attestation, and is never granted to emulated, local, imported or synthetic records.
- v1 handles one repository, one job, one old/new Linux image pair and one patch revision. Fleet aggregation, PR creation, automatic package installation, and workflow execution are out of scope.
- Report content hashes detect accidental mixups; they do not authenticate who produced an imported export.
- `make package` builds for Linux x86_64 only. The HTML report itself is portable and offline.
- Build outputs are bounded and raw logs are opt-in; a full unbounded build log is intentionally not stored in the shareable record.

## Repository layout

```
examples/static-site/             checked-in static-site fixture: .github/workflows/pages.yml,
                                      site/build.sh and two files under site/src/ (not an active deploy)
examples/customer-report/         synthetic customer-facing example report (visibly labelled SYNTHETIC DATA)
examples/sample-output/           actual synthetic run/manifest/findings/patch artifacts from make demo
fixtures/undertow-export-v1.json  Undertow v1 contract fixture (synthetic)
src/{cli,workflow,capture,inventory,evidence,rules,patch,verify,report}/
tests/                              unit tests + acceptance, security and Undertow contract tests
scripts/{demo,e2e-smoke,package}.sh
docs/{schema,decisions,pilot}.md
Makefile, Cargo.toml, Cargo.lock, README.md, STATUS.md, CHANGELOG.md, LICENSE, THIRD_PARTY.md
```

The versioned data schema is in `docs/schema.md`. Design decisions and their reversal costs are in `docs/decisions.md`. The pilot proposal, scope, pricing hypothesis and outreach draft are in `docs/pilot.md`.
