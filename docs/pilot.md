# Vestigium pilot proposal

**Request a pilot:** <https://github.com/RavaniRoshan/vestigium/issues/new?template=pilot-request.yml> · **Product page:** <https://ravaniroshan.github.io/vestigium/> · **Example report:** <https://ravaniroshan.github.io/vestigium/showcase/report.html>

This is a product hypothesis for review, not a claim of paid demand. No customer has been contacted, no payment has been received and no pricing has been validated.

## Proposed scope

**$350 fixed-fee migration for one repository, up to three related GitHub Actions build jobs, one old/new Linux runner image pair, and one revision of the patch.**

We only accept a job when:

- the baseline build is reproducible from a clean checkout of one commit;
- the customer can provide a controlled target environment (a disposable image, container or runner where the build command can be run);
- a build-only command can be exercised without deploying or publishing;
- a human approves any real GitHub Actions run separately.

The free local CLI solves one job. The paid work is hands-on migration and verification: resolving the workflow/job/step, capturing source and target evidence, reviewing the proposed diff, testing on the target, producing the before/after report, and handing over rerun and rollback instructions.

### Deliverables

1. A reviewable unified diff (`candidate.patch`) limited to the selected job’s literal runner label and an optional allowlisted setup step (or a reviewed image recipe fragment if the image-prerequisite mode is chosen).
2. A self-contained offline before/after report (`report.html`) plus `manifest.json` and `findings.json`, including command evidence, status table, patch with line numbers, output comparison, unknowns, and rollback steps.
3. Rerun commands and the separate manual-only verification workflow (`manual-verify.yml`) stored outside active workflows.
4. A short handover call walking through observed dependencies, suspected incompatibilities, and what is experimentally verified vs not.

### Explicitly out of scope for the first offer

- More than three related build jobs, more than one old/new image pair, or multiple patch revisions.
- Fleet aggregation across repositories.
- Automatic package installation, automatic PR creation, or executing deployments/publishing steps.
- Verifying that GitHub Actions itself runs a patched workflow; the first deliverable verifies the build command and declared outputs.
- Subscription billing. If migrations turn out to be occasional, keep it a fixed-fee service and do not build a subscription.

## Delivery checklist

Copy this into a customer workspace and tick items with evidence paths.

- [ ] Customer confirms repository, commit, job(s), old image label and target image label.
- [ ] Reproducible baseline confirmed: clean tracked checkout, same build command, build-only command, no deployment/publishing.
- [ ] `vestigium init --workflow <path> --job <id> --step <n>` reviewed; resolved step name/command printed before config saved.
- [ ] Source capture (`--role source`) on the old image; raw logs off unless explicitly agreed.
- [ ] Target capture (`--role target`) on the new image with the same command and build inputs.
- [ ] `vestigium compare` reviewed; findings show observed facts, pointers, candidate dependencies and states (`observed`, `suspected`, `unresolved`, `unsupported`).
- [ ] If a PATH mismatch is reported, resolution is explained before recommending any package install.
- [ ] `vestigium propose` mode chosen:
  - [ ] `workflow` (default): explicit setup step before the build step, adding only allowlisted package(s) and changing the literal runner label.
  - [ ] `image`: only the runner label changes; reviewed `image-recipe.sh` fragment is supplied for the managed target image.
- [ ] Patch applied and tested in a clean checkout / disposable target; user’s working tree is never modified by `propose`.
- [ ] Repaired capture (`--role repaired`) on the target with the setup in place.
- [ ] `vestigium verify` passes with equivalent non-empty declared outputs and a setup delta tied to the candidate patch SHA-256.
- [ ] Verification level stated honestly: `build-command` vs `hosted-runner`; emulation/local/imported/synthetic evidence never earns a hosted badge.
- [ ] Real GitHub Actions run considered only with separate approval; workflow verification is separate from build-command verification.
- [ ] Deliverables handed over: patch, report directory, rerun commands, rollback instructions, unknowns.
- [ ] Rollback walked through: `git checkout -- <workflow>`, remove copied manual workflow, remove package only on the disposable target, delete generated reports.
- [ ] Time log completed (investigation, setup, capture, verification, report review).

## Pricing hypothesis and measurement

- **Hypothesis:** $350 fixed for the scope above.
- **Gross rate at four hours:** $350 / 4 h = **$87.50/hour before overhead**. This is an arithmetic illustration of the proposed price, not a realized margin.
- **Costs to subtract:** investigation, setup, environment preparation, report review, follow-up and any unbilled target-image work.
- **Primary customer metric:** time from the first failing build job to a successful equivalent build, compared with the engineer’s normal process (reading logs, guessing packages, editing YAML, rerunning CI). Also record operator minutes and number of manual steps.
- **Drop condition:** if target images are not reproducible, customer-controlled testing is unavailable, or the migration is a one-line package install that a normal log scan solves faster, sell nothing or sell only the report/diff as a smaller service. If migrations are occasional, abandon subscription ideas.
- **Payment/logistics:** sending and billing remain manual for the pilot; there is no checkout, subscription or automated billing in the software.

### Time log (honest, observed vs not measured)

| Activity | Measurement | Result |
| --- | --- | --- |
| This implementation session on 2026-12-25 | Filesystem timestamp of `plan.md` saved at 08:20:21 UTC vs final status write at 09:10 UTC | About 50 minutes of development/setup time, not customer migration time; no stopwatch was running |
| Demo build source capture | `vestigium capture` progress | ~69 ms build (total capture includes inventory) |
| Demo build target capture | `vestigium capture` progress | ~25 ms build, exit 127 |
| Demo repaired capture | `vestigium capture` progress | ~68 ms build |
| `make check` | Command wall time | Under 10 s including compile/test/smoke on this machine |
| Customer discovery, image setup, patch review, report walkthrough | **Not measured** — no customer session has occurred | To be filled during the pilot |

Do not compare the demo’s sub-second build times with a human CI loop; they only show the harness overhead. The customer metric requires a real failing GitHub Actions job and a real target image.

## Why Vestigium vs a simple scanner or the first failing log?

A simple scanner (or a human reading the first failing log) can often identify `rsync: command not found` faster than any tool. Vestigium should win only when the extra structure is useful.

| Criterion | First failing log / `grep` | Vestigium |
| --- | --- | --- |
| Identify `rsync` missing | Fast | Requires two captures and init |
| Distinguish package absent vs PATH mismatch | Manual investigation | Explicit `RM-PATH-MISMATCH` vs `RM-MISSING-EXECUTABLE` with package/PATH evidence |
| Avoid blaming probed-but-unused tools | Manual | Non-findings; only failure-implicated tools become suspected |
| Produce a minimal reviewable patch | Manual YAML edit | Line-based patch, `git apply --check`, second proposal empty, never edits worktree |
| Warn that exit 0 can still have a different site | Manual `/diff` | SHA-256 output comparison and rejection of empty outputs |
| Verify a repair | Manual rerun/compare | `verify` checks roles, baseline digest, command, image, outputs, patch hash, setup delta, and labels verification level |
| Report for a platform lead | Manual notes | Offline report with evidence, status table, numbered patch, unknowns, rollback |
| Handling mismatched baseline / dirty tree / stale patch | Easy to miss | Refuses or fails with actionable checks |

The honest conclusion: for a trivial single-tool break, the first failing log may be faster. Vestigium’s value is the reviewable, reproducible evidence chain and report, and the pilot must measure whether that saves the platform engineer more time than it costs. These comparisons are hypotheses until measured with a real engineer and job.

## Draft outreach message

Subject: Fixed-fee migration for one GitHub Actions Linux build job?

Hi [Name],

When a GitHub Actions build moves to a new Ubuntu image (for example `ubuntu-22.04` to `ubuntu-26.04`), a hidden tool such as `rsync` can break, and it is easy to confuse a missing package, a PATH mismatch and a build that exits 0 but produces a different site.

I’m offering a small fixed-scope migration for $350: up to three related build jobs in one repository, one old/new Linux image pair, and one revision of the patch. You get a minimal workflow diff, a before/after offline report with command evidence and output checksums, rerun steps and rollback instructions. The local CLI is free to try (`make demo`), and the first pilot also requires a controlled target environment where I can run the build-only command—no deploy or publishing.

If you have a failing migration, reply with the repository/commit (or a sanitized copy), the workflow job name, and the old/new runner labels. I’ll confirm whether the baseline is reproducible before proposing anything. Pricing is an experiment and nothing is sent or billed automatically.

[Your name]
[Contact]

## Internal verification notes

- Demo: `make demo` runs an **emulation** using temporary executable directories and prints the report path; it does not remove system packages.
- External integration: Undertow v1 import is implemented against a synthetic contract fixture only; see README’s exact manual verification path.
- No real two-image or clean-checkout hosted run was possible in this local environment; that remains a prerequisite before offering the pilot.
