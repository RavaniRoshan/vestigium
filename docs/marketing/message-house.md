# Vestigium message house

Derived from `docs/marketing/positioning.md`. Proof points are labelled **Measured**, **User-provided**, **Estimated** or `[needs source]`. This file is a messaging source, not evidence that any customer exists.

## Roof

- **Tagline:** **Trace the build. Prove the move.**
- **One-liner:** Vestigium turns a failing GitHub Actions runner migration into a minimal, validated workflow patch and an offline evidence report that shows whether the repair actually produced the same site.
- **Audience:** Platform, DevOps and build engineers moving one GitHub Actions Linux build job from an older Ubuntu runner image to a newer one.
- **Category frame:** local evidence-first build-migration CLI (not a fleet manager, workflow executor or deployment tool).

## Three value pillars

### Pillar 1 — See what actually changed (Don’t blame the first missing name)

- Missing executable, PATH mismatch while the package is installed, interpreter/launcher mismatch and exit-0 output drift are separate findings.
- Teams probed but never implicated in the failure are explicit **non-findings**, not confirmed dependencies.
- Missing package ownership (`dpkg-query` unavailable) stays visible as unknown instead of turning into a fake “not installed”.

Proof points:

- **Measured:** `tests/acceptance.rs::path_differs_while_package_installed_explains_resolution_and_refuses_patch` uses real `dpkg-query` and sees `RM-PATH-MISMATCH` / `package_installed: true` / `path_mismatch: true`.
- **Measured:** `rules::tests::probed_but_unused_tool_is_not_a_finding`.
- **Measured:** `rules::tests::missing_pip_launcher_but_working_module_is_not_auto_patchable`.
- **User-provided (brief):** first happy path is a static-site build depending on `rsync`.

### Pillar 2 — Change only what must change (Review the diff, not a rewritten file)

- `propose` edits only the literal `runs-on` value and inserts one fixed allowlisted setup block before the selected build step.
- Comments, indentation, line endings, unrelated jobs, action versions and permissions are preserved because YAML is never reserialized.
- The diff is applied and reparsed in a clean temporary copy with `git apply --check`; a second proposal against the patched file is empty.
- The user’s working tree is not edited by default; `manual-verify.yml` is written under the report directory, never `.github/workflows/`.

Proof points:

- **Measured:** `tests/acceptance.rs::happy_path_capture_compare_propose_verify_with_real_rsync_emulation` (61-test suite).
- **Measured:** `tests/acceptance.rs::second_proposal_against_patched_workflow_is_empty`.
- **Measured:** `patch::tests::runner_label_replacement_preserves_comments_and_line_endings`.
- **Measured:** `tests/acceptance.rs::image_prerequisite_mode_only_changes_label_and_emits_reviewed_recipe`.

### Pillar 3 — Prove the repair (A passing exit code is not proof)

- Requires source pass, target failure consistent with the rule, repaired pass, common build-input digest, same command, compatible job/step, equal known image identity on target and repaired, complete captures, non-empty equivalent declared output SHA-256 checksums, declared-only patch, repaired workflow hash, setup delta tied to the candidate patch SHA-256, and a manual verification workflow.
- Separation is explicit: `build-command` verification vs an actual hosted-runner workflow run (`workflow_verification: not-performed`). Emulation, local/imported/synthetic evidence and operator-only runner-kind claims cannot earn the hosted-runner badge.
- Multiple simultaneous fixes report **bundle success only**.
- The offline report shows the top-line job/images/verdict/verification level, status table, command evidence, findings, line-numbered patch, output comparison, unknowns and rollback commands.

Proof points:

- **Measured:** `tests/acceptance.rs::empty_output_repair_is_rejected_even_when_build_exits_zero`.
- **Measured:** `tests/acceptance.rs::multiple_missing_tools_yield_bundle_success_only`.
- **Measured:** `tests/acceptance.rs::synthetic_records_cannot_earn_hosted_runner_badge`.
- **Measured:** `tests/report_security.rs::report_escapes_untrusted_text_and_drops_seeded_fake_secrets`.
- **Measured:** `examples/customer-report/report.html` (synthetic, visibly labelled).

## Proof points by persona

| Persona | What they need to believe | Proof point (status) |
| --- | --- | --- |
| Platform engineer doing the migration | “This finds the real cause, not just the first missing binary.” | Distinct RM-PATH-MISMATCH vs RM-MISSING-EXECUTABLE; non-findings; exit-0 output drift test (**Measured** in tests, synthetic fixtures) |
| DevOps / SRE lead approving the change | “I can review the exact diff and know what was and wasn’t verified.” | Minimal line-based patch, `git apply --check`, second-proposal-empty, build-command vs hosted-runner levels, offline report with unknowns/rollback (**Measured** locally) |
| Security-conscious maintainer | “Trying it won’t leak my repo or require a hosted service.” | Local binary, no network at runtime, redacted argv/raw paths, raw logs opt-in, self-contained report CSP (**Measured** by tests; no security certification claimed) |
| Engineering manager / consultant | “Can I try it without a sales call?” | Free CLI + synthetic report + $350 fixed-scope pilot; no customer has paid yet (**User-provided** price hypothesis) |

## Working-backwards PR-FAQ spine (launch-day tense, incomplete evidence flagged)

### Headline

**Vestigium makes GitHub Actions runner migrations reviewable and provable**

### Subhead

A local Rust CLI captures the same build on source and target runners, proposes the smallest validated workflow diff, and verifies the repaired build against exact output checksums.

### Summary

Moving a GitHub Actions build from one Ubuntu runner image to another can fail for at least four different reasons: a binary is missing, a package is installed but `PATH` differs, an interpreter or launcher is broken, or the build exits `0` while producing a different site. Logs blur those together. Vestigium records both runs as versioned evidence, keeps the distinctions explicit, generates a minimal workflow patch, and requires a repaired run with equivalent outputs before it calls a dependency confirmed.

The free CLI solves one job. Teams that want hands-on migration and verification are offered a $350 fixed-scope pilot for up to three related jobs in one repository, one old/new image pair and one revision of the patch. Hands-on results and customer demand remain to be validated.

### Customer quote

`[needs real customer quote — do not fabricate]`

### External FAQs (5)

1. **Does Vestigium run my GitHub Actions workflow?** No. It never interprets workflow YAML as instructions to execute. Only the explicit argv after `--` in `vestigium capture` is run.
2. **Does it need Undertow or ptrace?** No for the core journey. Undertow v1 import is optional and is currently contract-tested against a synthetic fixture only.
3. **Why did it not patch when `rsync` was missing?** If `dpkg-query` says the package is installed but the executable is not on PATH, it reports `RM-PATH-MISMATCH` and refuses an automatic install. See the acceptance test.
4. **Is a green verification the same as a green GitHub Actions run?** No. `verify` produces build-command evidence and sets `workflow_verification: not-performed`. A real Actions run needs separate approval and is a separate evidence level.
5. **Is my data uploaded?** No. Reports are standalone HTML with inline CSS and no scripts or external requests. Raw logs are off by default; command arguments are redacted; only executable basenames are stored.

### Internal FAQs (5)

1. **Is the $350 price validated?** No. It is a hypothesis from the brief; no customer has paid. Four hours at $350 grosses $87.50/hour before overhead. Do not present it as proven.
2. **What if a simple `grep` is faster?** For one obvious missing tool it probably is. Vestigium must justify itself through evidence separation, validated patch generation and sign-off report; `docs/marketing/funnel.md` treats this as the central validation question.
3. **Why not SaaS or subscription?** Migrations may be occasional and the hard part is hands-on verification. Ship a free local CLI first; add fleet aggregation only if two teams ask to repeat across repositories.
4. **What about real Undertow exports and real hosted runners?** Not exercised here. The README documents the manual verification path; any real export gets a contract test before mapping changes.
5. **What is the first acquisition goal?** Not mass traffic. Get 10 qualified conversations / 3 pilot intakes with reproducible baselines and a controlled target environment, then measure actual operator time from first failing job to equivalent passing build.

## Per-channel angles (angles, not final copy)

| Channel | Angle | Lead proof point | Persona |
| --- | --- | --- | --- |
| GitHub repo/README | “What changed, what to patch, did it work” with synthetic report | 61 tests; exact output checksums; fail-closed states | Platform engineer |
| Show HN | A local tool that refuses to fake confidence in CI migrations; honest limitations | Evidence states, minimal patch, no hosted service | Developer/eng audience |
| r/githubactions | Practical ubuntu-22.04 → 26.04 debugging story: missing package vs PATH vs exit-0 drift | Acceptance cases + demo command | GitHub Actions user |
| r/devops | Why “it passed in CI” is not proof of equivalent build output | Output hashes, setup delta, patch hash | DevOps/SRE |
| r/rust | A Rust CLI built around yaml-rust2 locations, pure rules and maud autoescaping | Architecture, 61 tests, offline binary | Rust developer |
| dev.to / blog | Tutorial: distinguish missing executable, PATH mismatch, empty output and silent drift | Real commands + diff + JSON excerpts | Search/learning audience |
| LinkedIn | Reviewable evidence for platform leads; $350 pilot pilot CTA | Report screenshot/HTML, rollback, no auto billing | Engineering managers/platform leads |
| X/Bluesky/Mastodon | Short build-in-public thread with a terminal diff and link | 60-second demo; exact hashes | General dev reach |
| Newsletters/podcasts | “Small tool, strict evidence” story | Free CLI + pilot offer + no paid demand claim | Curated dev audiences |
| Direct outreach (10 leads) | Offer a free 15-minute diagnosis of one failing job; pilot only if baseline reproducible | Checklist + clear scope | Beachhead |
