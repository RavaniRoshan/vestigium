# Ready-to-post Vestigium launch copy

Post manually from Roshan’s accounts. Each channel gets a different angle. Do not post all of these on the same day. All claims below are limited to what the repository actually demonstrates.

Link hub:

- Repository: `https://github.com/RavaniRoshan/vestigium`
- Landing page: `https://ravaniroshan.github.io/vestigium/`
- Synthetic example report: `https://ravaniroshan.github.io/vestigium/showcase/report.html` (also `examples/customer-report/report.html` in the repo)
- Pilot request: `https://github.com/RavaniRoshan/vestigium/issues/new?template=pilot-request.yml`
- Release: `https://github.com/RavaniRoshan/vestigium/releases/tag/v0.1.0`

---

## 1. Show HN

**Title (≤80 chars):** `Show HN: Vestigium – trace and verify GitHub Actions runner migrations`

**Body:**

Hi HN,

I built Vestigium, a local Rust CLI that helps move one GitHub Actions Linux build job to a new runner image. It is open source and there is no hosted service.

The failure I kept seeing is not just “a command is missing.” When a job moves from e.g. `ubuntu-22.04` to `ubuntu-26.04`, there are at least four different cases:

1. the executable is missing (package absent);
2. the package is installed, but `PATH` does not resolve it;
3. an interpreter/launcher is wrong (e.g. `pip3` missing while `python3 -m pip` works);
4. the build exits 0 but produces a different site.

Vestigium captures the same commit on source and target (`vestigium capture --role source|target --out ... -- <argv>`), compares the records, and separates observed facts, suspected dependencies and experimentally verified repairs. For the allowlisted missing-tool case, `vestigium propose` generates a unified diff that changes only the literal `runs-on` label and inserts one setup step before the selected build step. It checks the diff with `git apply --check` in a clean temporary copy, applies it there, reparses it, and asserts a second proposal is empty. It never edits your working tree.

Then `vestigium verify` requires source pass, target failure consistent with the rule, repaired pass, common build-input digest/command/image identity, non-empty equal output SHA-256 checksums, and a setup delta tied to the patch hash. It explicitly reports `build-command` vs `hosted-runner`; emulation/imported/synthetic/operator-only evidence cannot earn a hosted badge.

Try it locally:

```bash
git clone https://github.com/RavaniRoshan/vestigium
cd vestigium
make bootstrap
make check
make demo
```

The demo is an **emulation**: it copies a real `rsync` binary into a temporary PATH directory for source/repaired runs and omits it for target; it does not remove system packages. The output is a report at a printed path plus a plain-text diff.

Honest limitations: the Undertow v1 import is tested only against a synthetic contract fixture (no live export was available), and `verify` does not verify an actual GitHub-hosted workflow run—only the build command and outputs. v1 supports one job in one workflow with a literal Linux runner label; matrices, reusable workflows, containers and services are unsupported.

I’m especially interested in feedback on whether the evidence/report is actually more useful than reading the first failing log, and what real migration cases break it. The synthetic example report is here: https://ravaniroshan.github.io/vestigium/showcase/report.html

There is also a proposed $350 fixed-scope pilot for up to three related jobs in one repo; no customer has paid and I’m not claiming demand yet. Details: https://github.com/RavaniRoshan/vestigium/blob/main/docs/pilot.md

---

## 2. Reddit — r/githubactions

**Title:** `ubuntu-22.04 → ubuntu-26.04 broke a build that exited 0 with a different site — I built a small CLI to separate the 4 causes`

**Body:**

I’ve been working through GitHub Actions runner migrations and noticed how easy it is to misdiagnose them. I wrote a local Rust CLI called Vestigium and would value feedback from people who actually maintain Actions builds.

Four different failures that look similar in logs:

- **missing package/executable** — e.g. `rsync: command not found`;
- **PATH mismatch while the package is installed** — dpkg says `rsync` is installed, but the captured PATH doesn’t resolve it;
- **interpreter/launcher mismatch** — e.g. `pip3` missing while `python3 -m pip` works;
- **silent output drift** — build exits 0 but the output files differ.

What it does:

```bash
vestigium init --workflow .github/workflows/pages.yml --job deploy --step 4
vestigium capture --role source --out old.json -- bash site/build.sh
vestigium capture --role target --out new.json -- bash site/build.sh
vestigium compare old.json new.json --out migration
vestigium propose migration --target ubuntu-26.04 --out candidate.patch
vestigium capture --role repaired --out fixed.json -- bash site/build.sh
vestigium verify migration fixed.json --patch candidate.patch --out final
```

`propose` changes only the literal `runs-on` line and inserts an allowlisted setup step before the build step; it validates the diff with `git apply --check` in a temp copy, never edits your working tree, and a second proposal is empty. `verify` checks outputs by SHA-256 and reports build-command evidence separately from an actual hosted-runner run.

Try the emulation demo (no system packages removed):

```bash
git clone https://github.com/RavaniRoshan/vestigium
cd vestigium
make bootstrap && make check && make demo
```

Honest scope: v1 supports one job in one workflow with a literal Linux `runs-on`, checkout/setup actions and a selected shell build step; matrices/reusable workflows/containers/services are rejected. Undertow import is contract-tested against a fixture only. No hosted Actions run was performed in development.

Synthetic report: https://ravaniroshan.github.io/vestigium/showcase/report.html

I’m not claiming it beats reading the first failing log yet—measuring that is exactly what I’m trying to figure out. If you have a real runner migration that failed weirdly, I’d love to hear the case.

---

## 3. Reddit — r/devops

**Title:** `“It passed in CI” is not proof a runner migration produced the same build — I built a local evidence-first CLI`

**Body (concise, discussion-oriented):**

A small thing I kept hitting in runner image migrations: the build can exit 0 and still produce a different artifact (timestamp, missing copy, changed base image), or fail because a package is installed but `PATH` differs. The first failing log line tends to send you to `apt-get install` even when that is not the cause.

I built **Vestigium**, a local Rust CLI that treats source and target captures as evidence records:

- It refuses to compare dirty revisions, changed commands, mislabeled roles, empty source outputs or incomplete evidence.
- It distinguishes `RM-PATH-MISMATCH` (package installed, executable unresolved on captured PATH) from `RM-MISSING-EXECUTABLE` (allowlisted package missing/unknown), and explains resolution before recommending installation.
- It proposes a minimal diff (`runs-on` label + one allowlisted setup step), validates it with `git apply --check` in a temp copy, and verifies output SHA-256 equality, common inputs/command/image, and a setup delta tied to the patch hash.
- It emits a self-contained HTML report with the numbered patch, evidence pointers, unknowns and rollback commands.
- It labels verification `build-command` vs `hosted-runner`; emulation/imported/synthetic evidence never gets a hosted badge. `workflow_verification` is explicitly `not-performed`.

Free local demo:

```bash
git clone https://github.com/RavaniRoshan/vestigium
cd vestigium
make bootstrap && make check && make demo
```

Example synthetic report: https://ravaniroshan.github.io/vestigium/showcase/report.html

Limitations are real: one job per run, v1 allowlist (`rsync`, `jq`, `python3`, `python3-pip`), Ubuntu target recommendation list, no live Undertow validation, no actual hosted Actions run. The paid pilot is a $350 fixed-scope experiment; no customer demand is claimed.

Question for r/devops: would you actually require output-equivalence evidence for a runner migration, or is a green workflow run enough in your team?

---

## 4. Reddit — r/rust

**Title:** `Vestigium: a Rust CLI for evidence-first GitHub Actions runner migration (yaml-rust2 locations, pure rules, maud report)`

**Body:**

I used Rust for a local CLI called **Vestigium** that compares one GitHub Actions build on two runner images, proposes a minimal workflow patch and verifies a repaired run.

Rust-relevant design bits:

- `yaml-rust2` event parser with markers for source line locations; no YAML reserialization. Patches are line-based edits that preserve comments, indentation and CRLF/LF.
- Pure `rules::compare_records(&RunRecord, &RunRecord) -> CompareResult` with no I/O, tested with constructed records.
- Versioned serde contracts (`vestigium.run.v1`, `vestigium.findings.v1`, `vestigium.manifest.v1`).
- `capture` runs only explicit argv, places the child in its own process group, cancels on SIGINT/SIGTERM, bounds stdout/stderr at 256 KiB each, and propagates the real exit code.
- Probe output is parsed for versions only; raw paths/env/raw stderr don’t enter shareable records.
- HTML report is rendered with maud autoescaping, inline CSS/CSP and no JS/external requests.
- `git apply --check` in a clean temp copy validates every generated diff; a second proposal against the patched file is asserted empty.

```bash
git clone https://github.com/RavaniRoshan/vestigium
cd vestigium
make bootstrap && make check && make demo
```

61 tests pass locally (unit, acceptance, report security and Undertow contract). The demo is an emulation using controlled temp executable dirs with a real `rsync` binary.

Known limitations: Undertow v1 import is fixture-tested only; no live hosted Actions run; v1 scope is one job/workflow and an allowlist of tools. The repo is at https://github.com/RavaniRoshan/vestigium and the synthetic report is at https://ravaniroshan.github.io/vestigium/showcase/report.html. Feedback on the Rust structure or test gaps welcome.

---

## 5. dev.to / Hashnode / blog tutorial

**Title:** `Exit 0 isn’t proof: debugging a GitHub Actions ubuntu-22.04 → ubuntu-26.04 migration`

**Subtitle:** Four different failures hide behind the same red build log — and one hides behind a green one.

**Outline with drafted sections:**

1. **The scenario** — A tiny static site runs `bash site/build.sh` on step 4 of a GitHub Actions job. Source: `ubuntu-22.04`. Target: `ubuntu-26.04`. Build script uses `rsync -a --delete "$src/" "$out"/` to copy two files.
2. **Failure 1: the executable is genuinely missing** — `rsync: command not found`, exit 127. What `vestigium capture --role target` records: `resolved: false`, `package_installed: false` on a normal target (or `null` with gap when `dpkg-query` is absent), `MISSING_EXECUTABLE:rsync`.
3. **Failure 2: package installed, PATH differs** — `dpkg-query` says installed, executable exists off PATH, `RM-PATH-MISMATCH` explains resolution and refuses automatic install. Include short test excerpt from `tests/acceptance.rs`.
4. **Failure 3: interpreter vs module** — `pip3` missing but `python3 -m pip --version` works; no system Python change is prescribed. Mention `RM-INTERPRETER-MISMATCH`.
5. **Failure 4: exit 0, different site** — `RM-OUTPUT-MISMATCH`; exact SHA-256 output checks; empty output cannot be a repair.
6. **What is safe to change** — `vestigium propose` inserts only allowlisted setup block and changes literal `runs-on`; shows diff; validates in temp copy; second proposal is empty; manual verification workflow stays under report dir.
7. **How verification stays honest** — list the checks; `build-command` vs `hosted-runner`; emulated/imported/synthetic/operator-only never hosted badge; bundle-only wording.
8. **Try it** — clone, `make bootstrap && make check && make demo`; links to repo, release, synthetic report and pilot issue template. State no customer has paid and the $350 pilot is an experiment.

---

## 6. LinkedIn

**Post:**

A runner migration can pass CI and still be wrong.

When a GitHub Actions build moves from one Ubuntu image to another, three very different failures often look alike in the log:

• a tool/package is actually missing
• the package is installed, but PATH doesn’t resolve it
• the build exits 0, but the site output changed

I built **Vestigium**, a local Rust CLI that turns a source/target build capture into a minimal, reviewable workflow patch and an offline verification report. It separates observed facts, suspected dependencies and experimentally verified repairs, and it refuses to call a dependency confirmed until the repaired build produces equivalent non-empty outputs with the same inputs, command and image identity.

The demo runs a static-site `rsync` migration in a controlled emulation. The generated report includes the exact diff, output SHA-256 checks, unknowns, rollback steps and the verification level (build-command vs actual hosted-runner run).

I’m also testing a small fixed-scope offer: $350 for up to three related jobs in one repository, one old/new Linux image pair and one patch revision. No customer has paid yet—this is an experiment, not a proven product. If you maintain GitHub Actions builds and have a messy runner migration, I’d value your feedback.

Try it: https://github.com/RavaniRoshan/vestigium
Example report: https://ravaniroshan.github.io/vestigium/showcase/report.html

---

## 7. X / Bluesky / Mastodon thread

1/ A GitHub Actions runner migration can fail in 4 different ways that look the same in logs: missing tool, installed package not on PATH, broken interpreter/launcher, or exit 0 with a different output. I built **Vestigium** to keep those separate.
2/ `vestigium capture` runs only the explicit argv you give it and records exit code, resolved tools, package evidence, runner identity and output SHA-256 hashes. Raw logs stay off by default.
3/ `vestigium propose` changes only the literal `runs-on` label + one allowlisted setup step. It validates the diff with `git apply --check` in a clean temp copy, never edits your working tree, and a second proposal is empty.
4/ `vestigium verify` demands source pass, target failure matched to a rule, repaired pass, common inputs/command/image, equal non-empty outputs and a setup delta tied to the patch hash. Emulation/imported/synthetic evidence can’t earn a hosted-runner badge.
5/ Try the 60-second emulation demo: `git clone https://github.com/RavaniRoshan/vestigium && cd vestigium && make bootstrap && make check && make demo`
Synthetic report: https://ravaniroshan.github.io/vestigium/showcase/report.html
v0.1.0, free CLI, Linux x86_64. Undertow import is fixture-tested only; no customer has paid. Feedback welcome.

---

## 8. Product Hunt (hold until 5+ real conversations)

**Tagline:** Trace the build. Prove the move.

**Description:** Vestigium is a free local CLI for migrating one GitHub Actions Linux build job to a new runner. It captures source and target evidence, distinguishes missing packages from PATH/interpreter issues and exit-0 output drift, proposes a minimal validated workflow patch, and verifies the repair with exact output checksums and an offline report.

Do not launch until the hosted landing page is live and the GitHub Release is verified.

---

## 9. Newsletter / podcast pitch email

**Subject:** Local CLI that makes GitHub Actions runner migrations reviewable (no hosted service)

Hi [Name],

I’m building **Vestigium**, a small local Rust CLI for a very specific problem: moving one GitHub Actions Linux build job to a new runner image without confusing a missing package, a PATH mismatch, an interpreter issue and an exit-0 output drift.

It captures the same commit on source and target, produces a minimal `git apply`-validated workflow diff, and verifies the repair against exact output checksums and a setup delta tied to the patch hash. Reports are offline HTML; raw logs are opt-in and command arguments are redacted.

The project is public at https://github.com/RavaniRoshan/vestigium and the synthetic example report is at https://ravaniroshan.github.io/vestigium/showcase/report.html. A 60-second demo is `make bootstrap && make check && make demo`.

If your audience likes honest engineering tools with explicit limitations (Undertow import is fixture-tested only; build-command verification is separate from actual hosted-runner workflow verification), I’d be glad to share more or do a short walkthrough.

There is also a $350 fixed-scope pilot experiment for teams, but no paid demand is claimed yet.

Thanks,
Roshan
