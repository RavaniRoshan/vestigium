# Vestigium positioning canvas

- **Date:** 2026-12-25
- **Owner:** Roshan (product owner)
- **Product / offering:** Vestigium v0.1.0 — a free local CLI that solves one GitHub Actions Linux build-job migration, plus a proposed $350 fixed-fee hands-on pilot for up to three related jobs in one repository, one old/new Linux image pair, and one patch revision.
- **Stage:** Working local alpha / pre-pilot. No customer has been contacted, no payment has been received, and no paid demand is claimed.
- **Evidence status:** Product behavior is **Measured** by the 61-test offline suite and local installed-artifact runs. Customer pain, reachability and demand are **Estimated / unvalidated** until interviews happen. Market-size numbers are intentionally not invented.

## 1. Real competitive alternatives

What a platform engineer actually does today when a GitHub Actions build breaks on a new runner image:

| Alternative | What it is | Why people use it | Gap Versus Vestigium |
| --- | --- | --- | --- |
| First failing log + `grep` | Read `rsync: command not found`, search the build script, edit YAML | Free, immediate, no setup | Does not distinguish missing package vs PATH mask vs interpreter; does not generate a minimal validated diff; no baseline/output/verification record; easy to miss exit-0 output drift |
| Hand-editing the workflow and rerunning GitHub Actions | Edit `runs-on` and add `apt-get install`, push, watch CI | Native environment | Slow feedback loop; needs push/CI access; hard to tell whether a missing package or PATH caused the failure; a passing CI run does not prove output equivalence |
| Pinning the old runner (`ubuntu-22.04`) / doing nothing | Stay on the old image | Zero work now | Deferred deprecation risk; no migration evidence; eventually forced |
| Generic YAML linters / action scanners | `actionlint`, YAML linters, Dependabot/Renovate | Catch syntax/action-version issues | Do not capture two runners, compare resolved tools/outputs, or produce a migration patch + evidence report |
| GitHub runner-image change logs / migration checklists | Release notes for the new image | Authoritative list of removed/changed software | General list, not your job’s observed dependency; no patch, no verification against your site |
| Trace/environment capture tools (ReproZip-style, Undertow exports) | Record syscalls/env/files | Rich low-level evidence | Heavy, opaque paths (`ext:` digests), and not a GitHub Actions patch/report workflow; Vestigium treats Undertow as an optional evidence adapter, not a dependency |
| Running the command manually on two machines | SSH/container/local run + `diff -r` | Direct | Manual bookkeeping of command/commit/inputs, no schema, no redaction defaults, no verification gate or report |

The status quo (first failing log + manual CI rerun) is the real competitor. Vestigium must beat it on reviewability and proof, not on the speed of reading one error line.

## 2. Unique attributes (verifiable in this repository)

| # | Attribute | Verifiable evidence | Status |
| --- | --- | --- | --- |
| A1 | Evidence states separate observed facts, suspected dependencies and experimentally verified repairs | `src/rules/mod.rs`, `src/verify/mod.rs`, `docs/schema.md`, `tests/acceptance.rs` | Measured (automated tests, synthetic/emulated runs only) |
| A2 | Minimal line-based workflow patch: only literal `runs-on` plus one allowlisted setup step; comments/indentation/line endings preserved; never reserializes YAML | `src/patch/mod.rs`, `tests/acceptance.rs::second_proposal_against_patched_workflow_is_empty` | Measured |
| A3 | Patch is checked with `git apply --check` in a clean temporary copy, applied, reparsed, and asserted to contain only declared changes; second proposal is empty | `validate_patch_with_git`, `assert_minimal_patch`, `validate_declared_patch` | Measured |
| A4 | PATH mismatch is distinguished from missing package and blocks automatic install | `tests/acceptance.rs::path_differs_while_package_installed_explains_resolution_and_refuses_patch` | Measured |
| A5 | Silent output drift (exit 0, different site) and empty-output “repairs” are detected/rejected | `tests/acceptance.rs::build_exits_zero_but_different_output_is_output_mismatch`, `empty_output_repair_is_rejected_even_when_build_exits_zero` | Measured |
| A6 | Probed-but-unused tools are explicit non-findings; interpreter/module resolution is compared for pip vs python3 | `src/rules/mod.rs`, unit tests | Measured |
| A7 | Privacy defaults: redacted argv, no raw stderr/raw paths in records, raw logs opt-in, imported evidence marked unauthenticated | `src/util.rs`, `src/capture/undertow.rs`, `tests/report_security.rs`, `tests/acceptance.rs` | Measured |
| A8 | Self-contained offline HTML report with full patch, line numbers, output hashes, unknowns and rollback commands | `src/report/mod.rs`, `examples/customer-report/report.html` | Measured |
| A9 | Process-group cancellation, bounded output, real exit-code propagation, atomic writes that preserve existing files | `src/capture/mod.rs`, `tests/acceptance.rs` | Measured |
| A10 | Undertow v1 export adapter with fixture contract, opaque `ext:` handling and incomplete-export recovery guidance | `src/capture/undertow.rs`, `fixtures/undertow-export-v1.json`, `tests/undertow.rs` | Contract fixture only — **not exercised against live Undertow** |
| A11 | Public, installable Linux x86_64 package with SHA-256 checksums | `Makefile`, `scripts/package.sh`, GitHub Release `v0.1.0` | Measured locally |

Claims not yet supported by evidence (do not put on marketing surfaces as facts):

- “Saves X hours” or “faster than manual debugging” — no customer timing measured. Mark `[needs source]`.
- “Works on any CI / any language / any runner” — v1 scope is one GitHub Actions Linux job with an allowlisted tool set. Do not say it.
- “Verified on hosted runners” — the local demo and verification are build-command evidence only. Hosted-runner badge requires real hosted captures and is still not a workflow verification.
- “Production-ready enterprise / SOC2 / secure” — not claimed. Honest status: v0.1.0, local alpha, no paid customers.

## 3. Value themes (attribute → benefit → value)

| Attribute | Benefit | Value to the beachhead |
| --- | --- | --- |
| A1 evidence states + A4 PATH-mismatch distinction + A6 non-findings | Stop blaming every absent tool and avoid installing a package that is already present | Lower risk of breaking a working target; faster, defensible triage |
| A2 minimal patch + A3 apply validation + A11 package | Review a small diff, see exactly what will change, and roll back | Change confidence without hand-editing YAML or risking unrelated workflow drift |
| A5 output checksums + verification gates + A8 report | Prove the rebuilt site is equivalent, including exit-0 drift, in a report a platform lead can review asynchronously | A clean sign-off artifact instead of “it passed once in CI” |
| A7 privacy defaults + A9 supervised capture | Run a build-only command safely; share evidence without leaking raw stderr, absolute paths or credentials | Security-conscious teams can try it on a real checkout |
| A10 Undertow adapter | Optional path for evidence from an exporter without requiring ptrace on the runner | Future flexibility without locking the core journey to a tracer |

## 4. Beachhead scoring

| Candidate segment | Serviceability (can we deliver now?) | Pain intensity | Reachability | Verdict |
| --- | --- | --- | --- | --- |
| **A. Platform/build engineer on a small team moving one GitHub Actions Linux build job from ubuntu-22.04 → ubuntu-26.04, with a controlled local/container target and a build-only command** | **5/5** — single-job CLI, free; pilot handles up to 3 related jobs | **4/5** — runner deprecation deadlines and silent output drift are costly | **3/5** — reachable through GitHub, DevOps communities, direct outreach | **Beachhead** |
| B. Agency/consultant maintaining many client GitHub Actions repos | 3/5 — one repo per engagement, no fleet aggregation yet | 4/5 — repeats often | 3/5 — direct outreach and referrals | Secondary; use to validate repeat demand |
| C. Enterprise platform team needing fleet aggregation, RBAC, SSO | 1/5 — explicitly out of scope for v1 | 4/5 | 1/5 | Not now |

Scoring is Estimated from the product scope and brief; it is not customer-validated. No market-size number is asserted.

## 5. Onlyness statement

**Vestigium is the only evidence-first migration CLI that turns a source/target build capture into a minimal, `git apply`-validated GitHub Actions workflow diff and a separate offline verification report, for platform engineers moving one Linux build job to a new runner.**

If a named alternative can honestly say that same sentence, or if the beachhead does not care about proof beyond a passing CI run, revisit the beachhead and pillars rather than softening the wording.
