# Vestigium | Move a Linux build to a new runner

Build brief for Codex · Product 1 of 3 · 25 December 2026 · Standalone

Build a local Rust CLI that helps a platform engineer migrate one GitHub Actions build job. Deliver a reviewable workflow patch and a report showing which commands passed on which machine. The first happy path is a site build that depends on rsync. The person approving the migration must distinguish an observed dependency, a suspected incompatibility and an experimentally verified fix.

## Customer and incentive

Sell a proposed $350 fixed migration for up to three related build jobs in one repository, one old and new Linux image pair, and one revision of the patch. Only accept jobs with a reproducible baseline and a customer-controlled test environment. Deliver the diff, before/after report, rerun steps and rollback instructions. At four hours of work this grosses $87.50/hour before overhead. Record investigation and setup time too. No claim of paid demand.

The free CLI solves one job. Charge for hands-on migration and verification. If two teams ask to repeat this across repositories, add fleet aggregation later. Measure time from first failing job to a successful equivalent build against the engineer's normal process. Ditch the subscription idea if migrations are occasional.

## How Codex should work with Roshan

Treat this file as an instruction to implement the product in the current repository. Roshan is the product owner and an engineering student who wants to understand the code. The working name is provisional. Read applicable AGENTS.md, inspect the tree, local tools and git status, preserve unrelated edits, then start the first runnable slice below. In an empty repo initialize the project. Do not spend the session producing another plan. Give an end user something they can run at every milestone.

- Default development target is Ubuntu under WSL2, 16 GB RAM, CPU only. Keep work on the Linux filesystem. No paid services or special hardware required for the demo. Report actual OS and versions. Favor a single process plus isolated workers where specified. Pin dependencies in a lockfile.
- At each numbered choice, ask one question in chat and wait for Roshan's answer before implementing the dependent behavior. Show a small example from the current build. Compare two viable options on the same criteria, recommend one, explain its downside and name what would change your mind. At kickoff, state the first deliverable and start coding. Ask the first choice after showing that deliverable. If a choice was already answered, cite it and proceed. Defaults below are recommendations. Do not treat silence as agreement. Continue independent tests or documentation while waiting.
- Avoid asking about routine naming, formatting or library minutiae. For a material change in cost, external data sharing, scope or irreversible operations, explain it before proceeding. Local implementation is authorized. No publishing, contacting prospects, paid workloads or edits to other repositories without permission.
- Each slice starts with a small failing test, then working code and a real demonstration. Explain one engineering concept in plain English using the change. Show the call path, an actual command with observed output, and one failure or tradeoff. Invite Roshan to predict one result before revealing it. The exercise is optional. Keep explanations brief and grounded in the code.
- Record decisions in docs/decisions.md with date, owner, alternatives, reason and reversal cost. Update STATUS.md with what works, last test result, limitations, pending choice and next command. Resume there after interruptions. Never invent test results. If an external integration is unavailable, implement the adapter, contract tests and exact manual verification path. Explicitly separate fixture results from real integrations.
- If a user selects an alternative, revise the affected acceptance tests and log the change. Finish all unaffected milestones. Exclude speculative platform features until the core user journey passes.

## User journey and architecture

A maintainer checks out the same commit on the source and target images, invokes the build through Vestigium, then imports both records locally. Build commands run only where the operator explicitly launches them. Vestigium never interprets workflow YAML as instructions to execute.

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

These are interfaces to implement. Set the sample step order to checkout, setup-node, configure-pages and build. Use one-based step numbering and show the resolved name and command before saving config. The walkthrough uses a generated sample with four steps. Print the correct step for other repositories. Support jobs defined in one workflow, a literal Linux runs-on label, checkout, explicit setup actions and one selected shell build step. Report matrices, reusable workflows, containers, services and expression-built runner labels as unsupported in v1. Do not execute deployments or publish steps.

Use one Rust package with clap, serde, serde_json, a maintained YAML parser with source locations, sha2, tempfile and a small autoescaping HTML renderer. Organize src/ into cli, workflow, capture, inventory, evidence, rules, patch, verify and report. Keep rules as pure functions of versioned records. External commands use argv arrays. Bound subprocess output, terminate the process group on cancellation and retain the real build exit code. Package a Linux x86_64 binary with checksums. Support report review anywhere the binary runs.

## Data contracts

- run.json v1 includes role, run ID, UTC time, repository revision, tracked changes status, build input digest, workflow and job identity, selected step, normalized command fingerprint, OS release, architecture, runner kind, image identifier if known, installed package versions for relevant tools, executable checks, child exit, duration, declared output checks and capture completeness. Keep raw logs local and opt-in. Store executable basenames and selected diagnostic codes in the shareable record. Record evidence origin per field.
- A finding has a stable rule ID, affected step, observed fact, source record pointer, candidate dependency, confidence state, proposed change and reason. States are observed, suspected, confirmed-on-target, unresolved and unsupported. Missing data must remain visible.
- Report directory contains manifest.json, findings.json, report.html and optional candidate.patch. Use schema version checks and content hashes to detect accidental mixups. Never describe imported evidence as independently authenticated.

## CLI exit codes

CLI usage errors return 2, unsupported or incomplete comparisons 3, failed verification 4 and success 0. Capture propagates the build status and records internal failures separately. Provide JSON output without terminal coloring. Keep progress on stderr.

## Build order

### Slice 1. Reproduce a hidden dependency

Create a tiny checked-in fixture resembling a static site. A shell script invokes rsync to copy two files. Set up controlled temporary executable directories with and without rsync, keep other inputs identical and use a real rsync binary for success. Pin a test-only path inside the fixture process. Do not remove system packages. A Python or Rust test harness may copy a known installed tool into a temporary directory. Document prerequisites. Explicitly mark this as an emulation. Produce source success, target failure and restored success. Compare resulting site file hashes. Ship the first make demo and a plain-text diff here.

**Choice 1.** Show the failing script and the exported evidence. Ask whether to ship a standalone CLI with optional Undertow integration or integrate as an Undertow subcommand. Recommend standalone to avoid requiring ptrace on runners. Explain the extra packaging cost. Keep the core library independent in either case.

### Slice 2. Capture and explain actual jobs

Implement portable capture using OS identification, executable resolution and dpkg-query on Debian-family systems. Distinguish missing executable, PATH mismatch, incompatible interpreter and unknown package owner. Begin with a small audited mapping for rsync, jq and Python. Never install packages automatically. Collect only inventory entries needed for those checks. For pip versus python3, compare interpreter and module resolution. A missing pip launcher alone is insufficient to prescribe a system Python change.

Add import support for an Undertow version 1 export. Inspect a real sample and pin its schema in a contract test before implementing the mapping. Read successful exec events as evidence of execution. A failed file open is only a clue. External paths can appear as per-run ext: digests. Never match those across runs or assume they identify a package. Prefer portable probes when opaque. Keep raw path collection off by default. A blocked tracer or truncated export yields incomplete evidence with a recovery suggestion. Do not change host restrictions.

**Choice 2.** Show the two available fixes for the rsync case. Ask whether to prefer an explicit workflow setup step or a prerequisite in a managed image. Recommend workflow setup for a single GitHub-hosted job. Compare reviewability, repeated installation time and privilege requirements. If image setup wins, emit a reviewed image recipe fragment and target-image change instead of inserting a package step.

### Slice 3. Produce a minimal patch

Identify the selected job by path and line range. Limit edits to the chosen literal runner label and an optional setup block before the selected build. Preserve comments, indentation, line endings, unrelated jobs, action versions and permissions. Do not reserialize the entire YAML. Refuse ambiguous anchors or duplicate keys. Use a closed package allowlist for target-specific recommendations. Explain when a configured package source is required. Never interpolate a captured command or error string into a generated shell command.

Write a unified diff. Check it with git apply --check in a clean temporary copy, apply it there and reparse. Assert only intended keys changed. A second proposal against the patched file must be empty. Never write into the user's working tree by default. Generate a manual-run verification workflow as a file under the report directory, separate from active workflows, with read-only repository access, no publishing, no inherited secrets and explicit build-only commands. Document that a real Actions run needs separate approval.

### Slice 4. Verify the repair

Require source pass, target failure consistent with the proposed rule, repaired pass and equivalent declared outputs. Compare a common baseline source digest, command, image identity on target and repaired runs, and a recorded setup delta tied to the candidate patch. Allow only the declared workflow change. Separate build-command verification from actual workflow verification. An image emulation, operator assertion, change in unrelated inputs, missing artifact check or unidentified runner cannot earn an actual hosted-runner badge. If several fixes change at once, report bundle success only.

**Choice 3.** Show a build that exits zero but produces a different site. Ask Roshan to choose byte equality or an explicit output manifest with normalized volatile fields. Recommend exact checksums for the first fixture. Explain why a timestamp may justify a narrower contract, and require named exclusions in the report.

### Slice 5. Ship a report a platform lead can review

Render a compact offline page. Top row shows job, source and target image, verdict and verification level. Below it show command evidence, a color-independent status table, the patch with line numbers, output comparison, unknowns and exact rollback steps. Include a print layout and copyable local commands. A redacted export must omit absolute paths, env values, private repo URLs and raw stderr. Test it with seeded fake secrets.

## Release tests and first customer demo

| Case | Required result |
| --- | --- |
| Source succeeds, target lacks rsync, restored target matches | One relevant change and correct evidence level |
| A tool is probed but unused | No confirmed dependency |
| PATH differs while the package is installed | Explain resolution before recommending installation |
| Build passes with an empty output directory | Reject repair |
| Redacted trace, denied tracing or absent dpkg | Portable fallback or visible uncertainty |
| Dirty revision, changed command, mislabeled target or stale patch | Refuse to certify |
| Matrix or generated YAML, malicious log text, cancelled child | No unsafe patch or unescaped report content |

Before offering the pilot, use a trusted build-only command on two disposable images. Demonstrate the patch in a clean checkout. Keep container and hosted evidence separate. Compare against a simple scanner and the first failing log, including operator time. Ship the useful diff and report even if a scanner wins. Remove unnecessary tracing complexity when it adds no value.

## Starting references

- Undertow export contract and privacy defaults
- Maxcode workflow and build script. Read-only examples of an implicit dependency. No failure is asserted.
- GitHub workflow syntax, runner images, ubuntu-latest-check and ReproZip.

## Delivery agreement

Add a root Makefile. On a clean checkout, `make bootstrap` installs locked development dependencies, `make test` runs the offline suite, `make demo` creates a fresh local example and prints the report path, `make check` runs formatting, static checks, tests and the end-to-end smoke test, and `make package` builds the installable artifact. Document prerequisites and a plain command equivalent for every target. Demo and tests must work after bootstrap without network access. Keep generated data out of version control except intentionally small fixtures.

Ship `README.md` with a first-run walkthrough, one real input example, uninstall instructions, supported versions, a troubleshooting table and known limitations. Add a versioned data schema, example outputs, a short architecture diagram, test fixtures, a changelog and an asset/license inventory. Package a customer-facing example report with synthetic data visibly labelled. Put the proposed scope, delivery checklist, pricing hypothesis and a draft outreach message in `docs/pilot.md`. Prices are experiments. Keep sending and billing manual.

Run the package from a fresh directory with paths containing spaces. Check that exported reports work offline, escape untrusted text, contain no hidden external requests and exclude local paths or credentials by default. Test cancel, partial writes and reruns. Preserve existing user files. Use staging directories and atomic finalization. Make failures actionable with the input location, reason and next command.

Finish by demonstrating one successful run and one intentionally rejected case using the installed artifact. Give Roshan the start command, changed files, actual pass/fail counts, one limitation and a five-minute exercise tied to a real function. State separately whether the software ships locally, whether an external integration was exercised and whether a customer has paid. A demo can prove the first of these. It cannot prove the other two.
