# Vestigium marketing funnel and channel plan

- **Date:** 2026-12-25
- **Owner:** Roshan (product owner)
- **Status:** Assets and public GitHub distribution are being prepared; social posting, outreach and paid pilots are manual and have not happened yet.
- **Ground rule:** No invented customers, quotes, benchmarks or paid demand. Every public claim must be traceable to `STATUS.md`, `docs/schema.md`, `docs/decisions.md` or a test.

## 1. The funnel

```text
REACH (see the problem)
   -> INTEREST (believe the approach is different)
      -> ACTIVATION (run the demo / try on a job)
         -> CONVERSION (request a $350 pilot)
            -> DELIVERY & REFERRAL (verified report -> repeat request)
```

| Stage | Job to be done | Primary assets | CTA | Leading indicators |
| --- | --- | --- | --- | --- |
| **Reach** | Make a platform engineer recognize the “moved Ubuntu runner, build failed / changed site” problem | GitHub repo + release, GitHub Pages landing page, README, community posts | “See the synthetic report” / “Run the 60-second demo” | Impressions where platform reports them, repo views, landing visits (if analytics added), post reactions/comments |
| **Interest** | Show this is evidence-first and refuses unsafe fixes instead of being another YAML linter | Landing page, `examples/customer-report/report.html`, README evidence table, `docs/schema.md` | “Open the offline report” / “Read the patch and verification checks” | Stars/watches, README click-through, report opens (if tracked), questions about PATH/emulation/hosted badges |
| **Activation** | Get the developer to run it locally on the emulation or on their own disposable checkout | Release tarball, `make bootstrap && make check && make demo`, README walkthrough | “Run `make demo`” / “Install v0.1.0” | Release downloads, clones, issues asking for help, completed demo reports, new pilot-request issues |
| **Conversion** | Turn a real failing job into a scoped paid pilot | `docs/pilot.md`, pilot-request issue template, direct outreach, 15-minute diagnosis call | “Open a pilot request” / “Reply with repo, commit, job, old/new labels” | Qualified pilot requests (clean baseline + controlled target), calls booked, paid pilots |
| **Delivery & referral** | Deliver a verified diff/report and earn repeat or referral | `vestigium verify` final report, rollback steps, handover call | “Share the report with your platform lead” | Time to first failing job → equivalent passing build, verified reports, referrals, repeat requests |

### North Star and guardrails

- **North Star for the pilot:** number of completed migrations with a verified `build-command` report and equivalent declared outputs (and, separately, real hosted evidence when available).
- **Leading indicator:** qualified pilot requests that meet all three filters: reproducible baseline, controlled target environment, build-only command.
- **Guardrail metrics:** zero unsafe install patches for PATH mismatch; zero hosted-runner badges without eligible evidence; zero reports leaking seeded fake secrets/raw paths; report anonymization checks pass.
- **Decision rule:** if the first 10 real conversations show that a simple log scan solves the job faster and nobody values the evidence report, do not push a subscription; keep the free tool and narrow the offer.

## 2. Channel portfolio

Priority is for a solo founder, zero paid budget, and a product that needs trusted technical feedback more than traffic.

| Priority | Channel | Audience | Angle / format | Asset / destination | Status / owner action |
| --- | --- | --- | --- | --- | --- |
| P0 | **GitHub repository** `RavaniRoshan/vestigium` | Developers finding the project | Public repo, description, topics, README, release | README → release/example report | Repo created; metadata/topics/release to configure |
| P0 | **GitHub Pages landing page** | Anyone arriving from a post | One-page funnel: problem → demo → evidence → CTA | `docs/index.html` → GitHub, release, showcase report, pilot issue template | File created; enable Pages in repo settings/API |
| P0 | **GitHub Release v0.1.0** | Users who want the binary | Built tarball + SHA-256 checksums + honest notes | Release assets under `dist/` | Created after final build |
| P0 | **Pilot request issue form** | Warm prospects | Structured intake: repo, commit, job, old/new label, target env, approval contact | `.github/ISSUE_TEMPLATE/pilot-request.yml` | File created |
| P0 | **Direct outreach: 10 hand-picked platform/build engineers or consultants** | Beachhead | Free 15-minute look at one failing runner migration; no pitch deck | Email/DM templates in `docs/marketing/outreach.md` | Manual; no messages sent yet |
| P1 | **Hacker News / Show HN** | Broad developer/startup audience | Honest build story: evidence-first CLI, refuses fake confidence | `docs/marketing/channel-posts.md` Show HN draft → repo | Manual post from Roshan’s account |
| P1 | **Reddit r/githubactions, r/devops, r/rust** | High-intent practitioners | Practical `ubuntu-22.04 → 26.04` post; separate angle per community; follow each subreddit’s self-promo rules | Drafts in `channel-posts.md` | Manual posts; stagger across days, answer comments |
| P1 | **dev.to / Hashnode / personal blog** | Search and long-form learners | Tutorial: “Exit 0 isn’t proof: debugging a GitHub Actions ubuntu-22.04 → ubuntu-26.04 migration” | Full publish-ready article in `docs/marketing/devto-blog-post.md`; rendered on our site at `https://ravaniroshan.github.io/vestigium/blog/exit-0-isnt-proof.html` | dev.to publish requires `DEVTO_API_KEY` or a logged-in browser session (not available here); manual publish |
| P1 | **LinkedIn** | Platform leads, SRE managers, consultants | Short lesson + reviewable report + pilot CTA | LinkedIn draft → landing/pilot page | Manual post |
| P2 | **Lobsters / X / Bluesky / Mastodon** | Developer curiosity | Short terminal/diff thread | Drafts in `channel-posts.md` | Manual |
| P2 | **Newsletters & podcasts** | Curated practitioners | Short pitch: “local CLI that separates suspects from confirmed repairs in CI migrations” | Pitch email in `channel-posts.md` | Manual; only relevant shows |
| P2 | **Product Hunt** | Launch-day traffic | Hold until 5+ real conversations and a working hosted walkthrough; avoid an empty launch | Landing page + example report | Later |
| P3 | **Awesome lists / open-source directories** | Passive discovery | Submit to Rust CLI and GitHub Actions lists once release/issues are tidy | GitHub repo/release | Later |

### Channel rules

1. Post as a human, disclose that it is your project, and answer technical questions.
2. Do not post the same text everywhere; each community gets the angle it cares about.
3. Never claim paid demand, customer use or hosted-runner verification.
4. Every post sends people either to the landing page or the repo; the repo sends them to the synthetic report, the demo and the pilot issue form.
5. Manual sending only. No scraping, no mass DMs, and no paid ads until the funnel converts from conversations.

## 3. 30-day launch cadence (suggested)

| Day | Action | Output / metric |
| --- | --- | --- |
| 0 | Publish GitHub repo, Release v0.1.0, GitHub Pages landing page, topics/homepage | Working public URLs; verify over HTTPS |
| 0–2 | Publish dev.to tutorial and LinkedIn post | Indexed tutorial, first clicks |
| 1–3 | Show HN post (weekday morning UTC; monitor comments) | Feedback, issues, repo traffic |
| 3–5 | r/githubactions post + answer questions | Qualified feedback from Actions users |
| 5–7 | r/devops and r/rust posts, tailored | Technical critique, Rust/DevOps interest |
| 5–10 | Send 10 direct outreach messages; book diagnosis calls | 10 sent, 2–5 replies, 1–3 calls |
| 10–14 | Convert first qualified request into a $350 pilot (invoice manually) | 1 signed pilot or documented rejections |
| 14–21 | Deliver pilot, capture before/after times, anonymized learning | Completed report + testimonial permission |
| 21–30 | Retro: which channel produced qualified conversations; iterate offer | Drop channels with zero qualified response; consider fleet only if repeat requests |

Dates slip if pilot delivery takes priority; marketing is manual.

## 4. Funnel measurement scorecard (fill in weekly)

Use only measured numbers from GitHub, email/DMs, and pilot records.

| Metric | Baseline 2026-12-25 | Week 1 | Week 2 | Week 3 | Week 4 | How measured |
| --- | --- | --- | --- | --- | --- | --- |
| Public repo live | Yes (once verified) | | | | | GitHub URL |
| Release downloads | 0 at creation | | | | | GitHub Release API `download_count` |
| Repo views / clones | Not yet checked | | | | | `gh api repos/RavaniRoshan/vestigium/traffic/views` / `clones` (14-day window) |
| Stars / watchers / forks | 0 / 0 / 0 | | | | | GitHub |
| Issues / pilot requests | 0 | | | | | GitHub issues |
| Direct outreach sent | 0 | | | | | Manual log |
| Replies / calls booked | 0 / 0 | | | | | Manual log |
| Qualified pilot requests | 0 | | | | | Intake checklist |
| Paid pilots | 0 | | | | | Invoices (manual) |
| Median operator time, first failing job → equivalent passing build | Not measured | | | | | Customer time log |
| Demo or verification failures found by users | Unknown | | | | | Issues |

## 5. Offer path on the site

- **Free:** Run `make demo` or install `v0.1.0` and solve one job locally.
- **Pilot:** `$350` fixed for up to three related build jobs, one repository, one old/new Linux image pair, one revision of the patch. Deliverables: diff, before/after report, rerun steps, rollback instructions.
- **How to request:** Open `<https://github.com/RavaniRoshan/vestigium/issues/new?template=pilot-request.yml>` with repo/commit, job name, old/new runner labels and confirmation of reproducible baseline/controlled target.
- **What is explicitly not sold yet:** automatic package installation, fleet aggregation, subscription billing, or verification that GitHub Actions itself ran a patched workflow.

## 6. Current completion state

- [x] Public GitHub repository created and initial commit pushed.
- [x] README polished with positioning, demo, docs map and pilot link.
- [x] Marketing strategy, message house, channel copy and outreach drafts written.
- [x] Landing page HTML + showcase report created in `docs/` for GitHub Pages.
- [x] Pilot-request issue template created.
- [x] Enable GitHub Pages and verify URL: https://ravaniroshan.github.io/vestigium/ (HTTP 200, showcase report HTTP 200).
- [x] Rebuild package after README changes, verify checksums, create GitHub Release v0.1.0: https://github.com/RavaniRoshan/vestigium/releases/tag/v0.1.0
- [x] Set repo description, homepage (https://ravaniroshan.github.io/vestigium/) and 8 topics (github-actions, rust, cli, devops, ci-cd, ubuntu, migration, software-supply-chain).
- [x] Landing page rebuilt using `docs/design.md` (warm cream / ink / orange CTA / weight-400 display / JetBrains Mono / hairline depth / product-only pastel timeline); responsive and accessibility checks passed at 1440, 768 and 390 px.
- [x] Full dev.to article published as an offline page on our own site: https://ravaniroshan.github.io/vestigium/blog/exit-0-isnt-proof.html
- [ ] Post to dev.to (blocked here: no `DEVTO_API_KEY`, no logged-in dev.to browser session). Use `DEVTO_API_KEY=<key> bash scripts/post-devto.sh`; dry-run verified.
- [ ] Post to external social channels (manual; requires Roshan’s accounts).
- [ ] Send outreach messages (manual).
- [ ] Conduct customer interviews and record actual timings (not done).
