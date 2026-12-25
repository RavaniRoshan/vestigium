# Vestigium direct outreach and discovery kit

- **Status:** Drafts only. No messages have been sent, no calls have been booked and no customer has paid.
- **Goal:** 10 targeted conversations with platform/build engineers or consultants who have a real GitHub Actions runner migration; 3 qualified pilot requests; 1 paid pilot.
- **Rules:** Personalize every message with a specific, truthful observation about the recipient’s public work or project. Send one follow-up only. Never imply customer usage or hosted-runner verification that has not happened.

## Who to contact (beachhead)

1. Platform / DevOps / build engineers at small-to-mid teams with a public GitHub Actions workflow and recent runner-label changes.
2. Freelancers or small agencies maintaining GitHub Actions for multiple client repos (they feel the same migration repeatedly).
3. Maintainers of static-site or docs projects that publish build output from a single job.
4. Developers who publicly complain about `ubuntu-22.04` deprecation or a missing tool after an image bump.

Avoid: large enterprises needing SSO/fleet controls (out of scope), people with no GitHub Actions footprint, and anyone who has asked not to be contacted.

## Cold email / DM (short version)

**Subject:** `Fixing one GitHub Actions runner migration for free?`

Hi [Name],

I saw [specific public project/post] uses GitHub Actions on [runner label]. I’m building **Vestigium**, a local CLI that captures the same build on two runner images, separates a missing package from a PATH mismatch or an exit-0 output change, proposes a minimal validated workflow diff, and verifies the repair with output checksums.

I’m looking for 10 real migration cases to learn from. If you have a build job that broke or felt risky when moving runner images, I’d be happy to look at it for 15 minutes—no pitch, and nothing runs on your repo without you.

The tool is public at https://github.com/RavaniRoshan/vestigium and a synthetic example report is at https://ravaniroshan.github.io/vestigium/showcase/report.html.

If it’s useful, I’ll send a short checklist. If not, no worries—and if you know someone wrestling with `ubuntu-22.04 → ubuntu-26.04`, feel free to pass it on.

Roshan

## Warm intro / referral request

Hi [Name],

I’m looking for platform or build engineers who’ve recently moved a GitHub Actions job to a new Ubuntu runner image and hit a confusing failure. I built a local CLI called **Vestigium** that separates missing packages, PATH mismatches, interpreter issues and exit-0 output drift, and verifies a repaired build.

Do you know one or two people who would be comfortable sharing a failing job or a sanitized workflow? I’m offering a free 15-minute look; no software is run on their systems without them.

Repo: https://github.com/RavaniRoshan/vestigium
Example report: https://ravaniroshan.github.io/vestigium/showcase/report.html

Thanks,
Roshan

## LinkedIn connection note (≤300 chars)

Hi [Name] — I built a local CLI for GitHub Actions runner migration evidence and am looking for real-world cases to learn from. If you maintain Actions builds, I’d value 15 minutes of your experience; no pitch, no repo access needed.

## Follow-up (send once, 4–6 days later)

Hi [Name],

Quick follow-up on my note about GitHub Actions runner migrations. If it helps, here is the 60-second local demo (no system packages are removed):

```bash
git clone https://github.com/RavaniRoshan/vestigium
cd vestigium
make bootstrap && make check && make demo
```

If you have a failing job, reply with just the job name and old/new runner labels—no secrets or repo access needed. If this isn’t relevant, feel free to ignore.

Roshan

## 15-minute diagnosis call script

1. **Context (2 min):** What job, which old/new runner labels, what changed, who owns the build?
2. **Observed failure (3 min):** What failing log line did you see? Did the build exit non-zero, or did it pass with different output? Was rsync/jq/python involved?
3. **Baseline check (3 min):** Can you reproduce from a clean checkout of one commit? Is there a build-only command? Is there a controlled target environment?
4. **Current workaround (3 min):** What have you tried? Did you install a package, change PATH, pin the old label, or do nothing?
5. **Close (4 min):** If reproducible, walk through the free CLI and the optional $350 pilot (up to three related jobs, one repo, one image pair, one patch revision). If not reproducible, state what is missing and do not offer a pilot.

Do not run anything on the prospect’s machine during the call unless they explicitly ask and control the environment.

## Qualification checklist (before quoting a pilot)

- [ ] One repository and one commit with a clean tracked checkout.
- [ ] One or up to three related build jobs.
- [ ] One old Linux runner label and one target Linux runner label.
- [ ] Literal `runs-on` (no matrix/reusable/container/service/expression-built label).
- [ ] Build-only command available; no deploy or publish step required.
- [ ] Controlled target environment (disposable image/container/runner) where the build command can run.
- [ ] Declared output directory identified.
- [ ] Customer understands a real GitHub Actions run needs separate approval and is not required for build-command verification.
- [ ] No secrets/raw logs are needed for the shareable report.

If any item fails, mark “not yet qualified” and explain what is needed; do not promise a verified migration anyway.

## Objection handling

| Objection | Honest response |
| --- | --- |
| “Why not just read the first log line?” | For one obvious missing binary, that is faster. Vestigium is for separating causes, generating a validated minimal diff and producing a report that proves the repair. If the log is enough for you, keep using the log; the npm-free CLI is there if you want the extra evidence. |
| “Is this just an `apt-get install` generator?” | No. It refuses to patch when a package is installed but PATH differs, detects exit-0 output drift and empty outputs, validates the diff with `git apply --check`, and requires a repaired run with equivalent outputs. |
| “Does it need root or ptrace?” | Core capture needs neither; it runs the explicit argv. The generated workflow setup step uses `sudo apt-get` only in the proposed YAML. Undertow import is optional. |
| “Can I trust the verification for a real GitHub-hosted runner?” | `verify` separates `build-command` evidence from an actual hosted-runner workflow run. Emulation/imported/synthetic/operator-only claims cannot earn the hosted badge, and `workflow_verification` is `not-performed`. |
| “Is my code or data uploaded?” | No. Reports are local/offline HTML; command arguments are redacted and raw logs are off by default. There is no hosted service. |
| “Why $350?” | It is a fixed-scope experiment for up to three related jobs, one repo, one image pair, one patch revision. At four hours it is $87.50/hour before overhead. No customer has paid yet, so treat it as a hypothesis. |
| “Can you handle 20 repos / all our teams?” | Not in v1. Fleet aggregation is deferred until repeat demand exists. |
| “Do you support GitLab / Jenkins / CircleCI?” | No. v1 is GitHub Actions only. |

## Log file for outreach (fill manually)

| Date | Name / handle | Channel | Context | Sent | Reply | Next step |
| --- | --- | --- | --- | --- | --- | --- |
| | | | | | | |
