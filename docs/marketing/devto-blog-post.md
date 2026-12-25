---
title: "Exit 0 isn't proof: debugging a GitHub Actions ubuntu-22.04 → ubuntu-26.04 migration"
published: false
description: "Four different failures hide behind a GitHub Actions runner migration — and one hides behind a green build. A practical walkthrough with Vestigium, capturing evidence, generating a minimal validated workflow diff, and verifying the repair."
tags: githubactions, devops, rust, tutorial
---

A runner migration can break your build in at least four different ways, and the logs blur all of them together.

You move a GitHub Actions job from `ubuntu-22.04` to `ubuntu-26.04`. The build goes red. You see something like `rsync: command not found`, add `apt-get install rsync`, rerun, and it passes. Or worse: it stays green, but the deployed site is different.

After working through this on a small static-site build, I built **Vestigium**, a local Rust CLI that treats a migration as an evidence problem:

1. Capture the same commit on the source and target runners.
2. Explain what actually changed.
3. Generate the smallest reviewable workflow diff.
4. Verify the repair against the declared outputs.

It is public at **https://github.com/RavaniRoshan/vestigium**, with a landing page at **https://ravaniroshan.github.io/vestigium/** and a synthetic example report at **https://ravaniroshan.github.io/vestigium/showcase/report.html**.

Here is the full walkthrough, including the failure cases that made me stop trusting “it passed in CI.”

---

## The sample job

The fixture is deliberately tiny: a static site with two files, built by `bash site/build.sh`.

The workflow has four steps:

```yaml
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

The build script uses `rsync` to copy the two files:

```bash
#!/usr/bin/env bash
set -euo pipefail

src="${VESTIGIUM_SITE_SRC:-site/src}"
out="${VESTIGIUM_SITE_OUT:-site/dist}"
mkdir -p "$out"
rsync -a --delete "$src/" "$out"/
```

The only “hidden” dependency is `rsync`, which is the point.

---

## Step 1: Resolve the build step before doing anything

```bash
vestigium init --workflow .github/workflows/pages.yml --job deploy --step 4 --output-dir site/dist
```

Observed output:

```text
Resolved step 4 (one-based): Build site
Resolved command: bash site/build.sh
Runner label: ubuntu-22.04
Outputs: site/dist
Saved config: .vestigium/config.json
```

Three details that matter:

- Step numbering is **one-based**, matching how humans talk about step 4.
- Vestigium prints the resolved step name and command **before** writing config, so you can catch a wrong selection immediately.
- It parses the YAML with `yaml-rust2` and keeps source line locations. It does not reserialize the workflow, and it never treats workflow YAML as instructions to execute.

The supported v1 surface is intentionally narrow: one job in one workflow, one literal Linux `runs-on` label, checkout/setup actions and one selected shell build step. Matrices, reusable workflow calls, container jobs, services, expression-built runner labels, YAML anchors and duplicate keys are rejected with explicit messages.

---

## Step 2: Capture source and target evidence

On the same commit and clean checkout, run the build on each machine:

```bash
vestigium capture --role source --out old.json -- bash site/build.sh
vestigium capture --role target --out new.json -- bash site/build.sh
```

For a local demo, we do not remove `rsync` from the system. Instead, the demo creates temporary executable directories: a source directory containing a copy of the real `rsync` binary and a target directory without it, then runs each capture with `PATH` pinned to that directory. The run records are explicitly marked `VESTIGIUM_RUNNER_KIND=emulated`, `VESTIGIUM_IMAGE_ID=emulated:ubuntu-24.04` and `VESTIGIUM_SYNTHETIC=1`; the report says **SYNTHETIC DATA** in a banner.

Observed demo output:

```text
== 2. source capture (controlled PATH containing real rsync) ==
Captured source run run-20261225090835-1d25d8ff5e3a: exit=0, duration=70ms, role=source
Wrote run record: /home/shiva/savent/demo-out/fresh run.mCakoF/old.json
Run ID: run-20261225090835-1d25d8ff5e3a
Build exit code: 0

== 3. target capture (controlled PATH without rsync; emulated failure) ==
Captured target run run-20261225090835-2e8be1b07b07: exit=127, duration=29ms, role=target
Selected diagnostics: MISSING_EXECUTABLE:rsync
Wrote run record: /home/shiva/savent/demo-out/fresh run.mCakoF/new.json
Run ID: run-20261225090835-2e8be1b07b07
Build exit code: 127
Target build exited 127 (expected non-zero).
```

What is actually in a `run.json` record (`vestigium.run.v1`)?

- `role`, `run_id`, UTC timestamps and duration
- git revision and tracked-changes status
- build input digest over worktree files (excluding the selected workflow, `.vestigium/`, declared outputs, the output record and raw log)
- workflow identity and selected step
- **normalized command fingerprint** (executable basename + argv)
- OS release, architecture, runner kind, image identifier when known
- probes for the closed allowlist: `rsync`, `jq`, `python3`, `pip3`
- `dpkg-query` package state on Debian-family systems (installed version, or `null`/unknown)
- child exit code, signal and cancellation state
- declared output files with SHA-256 checksums
- fixed diagnostic codes and per-field evidence origins

Raw stdout/stderr is **not** stored in the record. The command line is redacted for storage (absolute paths become `<redacted-path>`, URLs `<redacted-url>`, secret-like assignments `<redacted>`). `--raw-logs` writes a separate local `<out>.raw.log` only when you ask for it.

Why the `dpkg-query` detail matters in the demo: the controlled PATH does not include `dpkg-query`, so the target record honestly says package ownership is **unknown**, not “rsync is not installed”:

```text
Target package state: package 'rsync' ownership is unknown (dpkg-query was unavailable or could not identify it).
```

The target capture exits **127**, the same status as the build it wrapped. Vestigium does not turn a failed build into a generic success.

---

## Step 3: Compare the records — evidence before inference

```bash
vestigium compare old.json new.json --out migration
```

Observed output:

```text
Comparison verdict: migration-candidate
Findings: 1
Non-findings: 3
  - RM-MISSING-EXECUTABLE [suspected]: Source run exited 0 and resolved 'rsync' on PATH. Target run exited 127 and emitted MISSING_EXECUTABLE for 'rsync'; the target executable probe did not resolve it. Target package state: package 'rsync' ownership is unknown (dpkg-query was unavailable or could not identify it).
Report: /home/shiva/savent/demo-out/fresh run.mCakoF/migration/report.html
Manifest: /home/shiva/savent/demo-out/fresh run.mCakoF/migration/manifest.json
```

The important part is the word **suspected**.

Vestigium keeps these states separate:

| State | Meaning |
| --- | --- |
| `observed` | A directly captured fact: exit 127, unresolved tool, package state, output mismatch, empty output |
| `suspected` | Source passed and target failed consistently with an allowlisted missing tool, but no repaired run has passed yet |
| `confirmed-on-target` | Set by `verify` only after the full baseline/command/image/output/setup-delta check passes |
| `unresolved` | Missing or inconsistent evidence; comparison is refused or needs operator action |
| `unsupported` | Dependency/workflow outside v1 scope |

The **three non-findings** matter too. In the demo, `jq`, `python3`, and `pip3` could not be resolved on either controlled PATH, but none of them was implicated in the failure. They appear as `TOOL_PROBED_NOT_USED`, not as confirmed dependencies. A tool being absent from a probe is not a diagnosis.

The comparison is a pure function over versioned records (`rules::compare_records`). It does not read raw stderr, run commands, or guess from a package name.

### The four cases that made me build this

These are the distinctions the rules and verification enforce:

1. **Missing executable** (`RM-MISSING-EXECUTABLE`) — target failed with a diagnostic naming an allowlisted tool; target probe did not resolve it; package is not installed or its ownership is unknown. This is the only auto-patchable case, and it stays `suspected` until verification.
2. **PATH differs while the package is installed** (`RM-PATH-MISMATCH`) — `dpkg-query` reports the package installed, but the executable does not resolve on the captured PATH. The finding explains resolution first and **refuses** an automatic install patch. Installing an already-installed package would not explain the failure.
3. **Interpreter/launcher mismatch** (`RM-INTERPRETER-MISMATCH`) — for `pip3`, Vestigium compares the launcher with `python3 -m pip`. If the module works and only the launcher is missing, it says so and does not prescribe a system Python change.
4. **Exit 0, different output** (`RM-OUTPUT-MISMATCH`) and **empty output** (`RM-EMPTY-OUTPUT`) — a green build is not equivalent output. Exact SHA-256 checksums are required by default. Named exclusions are possible, but every exclusion must appear in the report. An empty output directory cannot be accepted as a repair.

There are also refusal rules for dirty/unknown revisions, changed commands, mislabeled record roles, unknown target failures, incomplete evidence and context mismatches. The report keeps missing data visible.

---

## Step 4: Propose the smallest safe patch

```bash
vestigium propose migration --target ubuntu-26.04 --out candidate.patch
```

Observed output:

```text
Candidate patch: /home/shiva/savent/demo-out/fresh run.mCakoF/candidate.patch
Patch sha256: 97156317c6365da57c8e36ab5b97acaab6674f9ca13a62066a6cb23d42490ab4
Fix mode: workflow-setup-step
Manual verification workflow: /home/shiva/savent/demo-out/fresh run.mCakoF/migration/manual-verify.yml
Updated report: /home/shiva/savent/demo-out/fresh run.mCakoF/migration/report.html
```

The full generated diff:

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

That diff is the entire change. Specifically:

- Only the selected job’s literal `runs-on` value and one fixed setup block before the selected build step are changed.
- Comments, indentation, line endings, unrelated jobs, action versions and permissions are untouched because the YAML is never reserialized.
- Package names come only from a closed compile-time allowlist (`rsync`, `jq`, `python3`, `python3-pip` mapped from `rsync`, `jq`, `python3`, `pip3`). Captured error strings or commands are never interpolated into generated shell.
- The diff is written to a temporary clean copy and checked with `git apply --check`, applied there, reparsed, and asserted to contain only the declared step/label changes.
- A second proposal against the patched file is empty.
- **Your working tree is not modified by `propose`.**

`--fix image` is the alternative when a managed target image is preferable: it changes only the runner label and writes a reviewed `image-recipe.sh` fragment into the report directory instead of inserting a package step into the workflow.

`propose` also writes `manual-verify.yml` **under the migration report directory**, never into `.github/workflows/`. It is manual-only (`workflow_dispatch`), uses `permissions: contents: read`, sets `persist-credentials: false`, never references secrets, excludes Pages publishing/configuration actions, and includes only setup actions plus the explicit build command. A real GitHub Actions run needs separate approval.

---

## Step 5: Verify the repair — and keep the evidence level honest

After reviewing the patch and testing the setup on a disposable target, capture the repaired run:

```bash
vestigium capture --role repaired --out fixed.json -- bash site/build.sh
vestigium verify migration fixed.json --patch candidate.patch --out final
```

In the emulation, the repaired capture gets the temp PATH with the real `rsync` restored. Both output files have exact matching hashes:

```text
source:
  site/dist/app.css sha256=bf11294f977c72a424a20dcaf5a4a30edae2f1744d876418a561a2fa6852ee55 size=146
  site/dist/index.html sha256=8f8c892473b8b9326a6a74f061d8a84860afcd9f9f6a67b755b074034d4ebb47 size=322
repaired:
  site/dist/app.css sha256=bf11294f977c72a424a20dcaf5a4a30edae2f1744d876418a561a2fa6852ee55 size=146
  site/dist/index.html sha256=8f8c892473b8b9326a6a74f061d8a84860afcd9f9f6a67b755b074034d4ebb47 size=322
```

Observed verification output (abridged to the headline lines):

```text
Verification: PASS
Verification level: build-command
Hosted-runner badge: NO (build-command evidence only)
```

`verify` reports pass only when all of these hold:

- source exited 0, target exited non-zero, repaired exited 0;
- roles are `source`, `target`, `repaired` and the target failure is consistent with the proposed rule;
- tracked-change status is clean and all three records share the same git revision;
- source/target/repaired share the same build-input digest;
- source/target/repaired share the same command fingerprint;
- workflow path, job id, selected step name and run text match;
- target and repaired have the same known image identifier and runner kind;
- captures are complete;
- source and repaired declared outputs exist, are non-empty, and have identical file names and SHA-256 checksums;
- the patch contains only the declared `runs-on` change and allowlisted setup block;
- the repaired workflow hash matches either the captured baseline or the declared patched workflow;
- each allowlisted tool the patch adds goes from unresolved on target to resolved on repaired.

Then there are the explicit honesty gates:

- **`build-command` vs `hosted-runner`:** `verify` verifies the build command and declared outputs. It does **not** verify that GitHub Actions ran the patched workflow; `workflow_verification` is `not-performed`.
- **Hosted badge:** an emulation, local run, imported Undertow export, synthetic record or operator-only `VESTIGIUM_RUNNER_KIND=github-hosted` assertion cannot earn the hosted-runner badge. The hosted classification also requires GitHub’s own hosted-runner indicators, and imported/synthetic records are blocked.
- **Bundle rule:** if several fixes change at once, the report states bundle success only; it does not attribute success to each dependency.

And a deliberate rejection from the same demo: if the repaired build exits 0 but produces an empty `site/dist`, verification fails with exit code **4**:

```text
Verification: FAIL
[FAIL] declared_outputs_present: a declared output is missing or empty; an empty output directory cannot earn a repair
[FAIL] outputs_equivalent: repaired declared output 'site/dist' is empty (file_count=0)
```

That case is why “the repaired build exited 0” is not enough.

---

## The report is the review artifact

`compare` produces `migration/manifest.json`, `migration/findings.json` and `migration/report.html`; `propose` adds the candidate metadata and `manual-verify.yml`; `verify` writes the final report directory with the patch and the verification summary.

The HTML report is fully self-contained: inline CSS, no scripts, no images or external fonts, no external requests, and a print layout. It includes:

- top row: job, source/target image, verdict, verification level;
- color-independent status table and command evidence;
- findings with rule ID, state, observed fact, record pointer, candidate dependency, proposed change and reason;
- line-numbered patch;
- exact output SHA-256 comparison and named exclusions;
- unknowns and visible gaps;
- copyable local commands and rollback steps.

Content hashes in `manifest.json` cover `findings.json`, `report.html`, the candidate patch and the manual workflow so accidental mixups are detected. They are not signatures: imported evidence is marked `authenticated: false` and is never described as independently authenticated.

---

## What about Undertow and privacy?

Vestigium includes an optional Undertow v1 export importer (`vestigium import-undertow export.json --role target --out new.json` or `capture --from-undertow`).

The rules for imported evidence are deliberately conservative:

- successful `exec` events become execution evidence;
- failed `open` events are clues only and never become dependency findings;
- per-run `ext:` digests are opaque: never matched across runs and never assumed to identify a package;
- raw paths are not collected (executable basenames only);
- a blocked tracer or truncated export yields `capture.complete: false` plus a recovery suggestion;
- imported evidence never earns a hosted-runner badge.

**Honest limitation:** the importer is tested against a synthetic contract fixture (`fixtures/undertow-export-v1.json`) in this repository. A live Undertow export was not available in the development environment, so no claim is made that it has been exercised against one.

---

## Try it

Requirements: Linux, Rust 1.85+ (tested with `rustc 1.99.0`), `git`, `rsync`, `python3`, `bash` and `make`.

```bash
git clone https://github.com/RavaniRoshan/vestigium
cd vestigium
make bootstrap   # cargo fetch --locked (network needed only here)
make check       # fmt + clippy -D warnings + 61 tests + E2E smoke
make demo        # fresh emulated rsync demo; prints report path + plain-text diff
```

At the time of writing, the suite has **61 passing tests, 0 failing** locally: 41 library unit tests, 15 acceptance integration tests, 2 report-security tests, 1 first-slice test and 2 Undertow contract tests. The demo is an emulation, not a real two-image run.

- Repository: https://github.com/RavaniRoshan/vestigium
- Release: https://github.com/RavaniRoshan/vestigium/releases/tag/v0.1.0
- Landing page: https://ravaniroshan.github.io/vestigium/
- Synthetic example report: https://ravaniroshan.github.io/vestigium/showcase/report.html
- Pilot experiment (no customer has paid; no paid demand is claimed): https://github.com/RavaniRoshan/vestigium/blob/main/docs/pilot.md

If you maintain GitHub Actions builds and have a messy runner migration, I’d love to hear which failure mode surprised you. The repo’s pilot request form is open at **https://github.com/RavaniRoshan/vestigium/issues/new?template=pilot-request.yml**.
