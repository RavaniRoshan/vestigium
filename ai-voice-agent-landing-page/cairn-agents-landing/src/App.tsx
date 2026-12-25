import CairnAgentsLanding, { type CnlScenario } from "./components/ui/cairn-agents-landing"

const REPO = "https://github.com/RavaniRoshan/vestigium"
const RELEASE = "https://github.com/RavaniRoshan/vestigium/releases/tag/v0.1.0"
const REPORT = "https://ravaniroshan.github.io/vestigium/showcase/report.html"
const PILOT = "https://github.com/RavaniRoshan/vestigium/issues/new?template=pilot-request.yml"

const VESTIGIUM_PALETTE = {
  bg: "#f7f7f4",
  night: "#0c0d0d",
  accent: "#f54e00",
  agent: "#176a4d",
  ridges: ["#efe9dd", "#e8dccb", "#d6c7b2", "#b9b7a6", "#7b917f", "#35443d"],
}

const VESTIGIUM_SCENARIOS: CnlScenario[] = [
  {
    label: "Missing rsync",
    alert: "Target build failed: exit 127 in .github/workflows/pages.yml, step 4.",
    reply: "Source resolved rsync; target did not. I marked RM-MISSING-EXECUTABLE as suspected, not confirmed.",
    replyLink: { label: "Open the synthetic report", href: REPORT },
    voice: "Did the package actually disappear?",
  },
  {
    label: "PATH mask",
    alert: "dpkg-query says rsync is installed, but the target PATH does not resolve it.",
    reply: "That is RM-PATH-MISMATCH. I explain resolution first and refuse an automatic install patch.",
    replyLink: { label: "See the verification rules", href: "#proof" },
    voice: "So installing it again would be wrong?",
  },
  {
    label: "Silent drift",
    alert: "Repaired build exited 0, but site/dist produced zero files.",
    reply: "Exit 0 is not proof. Verification rejects declared_outputs_present and outputs_equivalent.",
    replyLink: { label: "Read the evidence model", href: "#proof" },
    voice: "Can a green build still fail verification?",
  },
]

const VESTIGIUM_STATS = {
  kicker: "What the evidence shows",
  title: "Small surface. Strict proof.",
  items: [
    { value: 4, label: "Failure modes kept apart" },
    { value: 61, label: "Automated tests passing" },
    { value: 2, label: "Site files compared by SHA-256" },
    { value: 350, prefix: "$", label: "Fixed pilot experiment · no customer has paid" },
  ],
}

const FAILURE_MODES = [
  {
    rule: "RM-MISSING-EXECUTABLE",
    title: "The executable is absent.",
    text: "Source resolves rsync; target exits 127 with MISSING_EXECUTABLE:rsync. Package state is not guessed when dpkg-query is unavailable.",
    note: "State: suspected. The only case that can become an automatic setup-step candidate, after a repaired run passes with equal outputs.",
  },
  {
    rule: "RM-PATH-MISMATCH",
    title: "The package is installed; PATH differs.",
    text: "dpkg-query reports the package installed while the executable does not resolve on the captured PATH. Vestigium explains resolution before recommending installation.",
    note: "No automatic install patch. Installing an already-installed package would not fix PATH resolution.",
  },
  {
    rule: "RM-INTERPRETER-MISMATCH",
    title: "The launcher or interpreter is wrong.",
    text: "For pip3, Vestigium compares the launcher with python3 -m pip. A missing launcher alone never prescribes a system Python change.",
    note: "Interpreter/module finding. Not a package install and not a system Python rewrite.",
  },
  {
    rule: "RM-OUTPUT-MISMATCH",
    title: "Exit 0, but a different site.",
    text: "Both builds succeed while declared output SHA-256 checksums differ. Empty output directories are rejected as a repair.",
    note: "Exact checksums by default. Any normalized or excluded field must be named in the report.",
  },
]

const LEDGER = [
  ["source_passed", "PASS", "source exit 0"],
  ["target_failed", "PASS", "target exit 127"],
  ["repaired_passed", "PASS", "repaired exit 0"],
  ["common_build_input_digest", "PASS", "source = target = repaired"],
  ["same_command", "PASS", "same argv fingerprint"],
  ["image_identity_target_repaired", "PASS", "same known image + runner kind"],
  ["outputs_equivalent", "PASS", "2 files · exact SHA-256"],
  ["patch_matches_declared_change", "PASS", "label + allowlisted setup only"],
  ["setup_delta_for_candidate_patch", "PASS", "rsync false → true"],
  ["actual_hosted_runner_badge", "NO", "emulation cannot earn hosted badge"],
  ["workflow_verification", "NOT PERFORMED", "real Actions run needs separate approval"],
]

const PATCH_LINES: Array<[string, string]> = [
  ["meta", "diff --git a/.github/workflows/pages.yml b/.github/workflows/pages.yml"],
  ["meta", "--- a/.github/workflows/pages.yml"],
  ["meta", "+++ b/.github/workflows/pages.yml"],
  ["hunk", "@@ -11,7 +11,7 @@"],
  ["ctx", " "],
  ["ctx", " jobs:"],
  ["ctx", "   deploy:"],
  ["del", "-    runs-on: ubuntu-22.04"],
  ["add", "+    runs-on: ubuntu-26.04"],
  ["ctx", "     steps:"],
  ["ctx", "       - name: Checkout"],
  ["ctx", "         uses: actions/checkout@v4"],
  ["hunk", "@@ -21,5 +21,9 @@"],
  ["ctx", "           node-version: 20"],
  ["ctx", "       - name: Configure Pages"],
  ["ctx", "         uses: actions/configure-pages@v5"],
  ["add", "+      - name: Ensure rsync is available"],
  ["add", "+        run: |"],
  ["add", "+          sudo apt-get update"],
  ["add", "+          sudo apt-get install -y --no-install-recommends rsync"],
  ["ctx", "       - name: Build site"],
  ["ctx", "         run: bash site/build.sh"],
]

const TRUTH = [
  {
    badge: "SHIPS LOCALLY",
    title: "The software runs on this machine.",
    text: "Linux x86_64 binary and offline HTML report. No hosted service, database or runtime network request.",
  },
  {
    badge: "FIXTURE ONLY",
    title: "The Undertow adapter is contract-tested.",
    text: "Successful exec events, opaque ext: digests and blocked exports are tested against a synthetic v1 fixture. No live Undertow export was available.",
  },
  {
    badge: "NOT VALIDATED",
    title: "No customer has paid.",
    text: "The $350 pilot is an experiment for up to three related jobs, one repository, one image pair and one patch revision.",
  },
]

function VestigiumSections() {
  return (
    <div className="v-site">
      <div className="v-wrap">
        <section id="failure" className="v-section" aria-labelledby="v-failure-title">
          <p className="v-kicker">01 / The failure</p>
          <h2 id="v-failure-title" className="v-h2">The first missing name in the log is not the diagnosis.</h2>
          <p className="v-lead">A runner migration has four very different failure modes. Vestigium keeps them apart before it recommends any change.</p>
          <div className="v-grid v-grid-2">
            {FAILURE_MODES.map((item) => (
              <article className="v-card" key={item.rule}>
                <span className="v-rule">{item.rule}</span>
                <h3>{item.title}</h3>
                <p>{item.text}</p>
                <p className="v-card-note">{item.note}</p>
              </article>
            ))}
          </div>
        </section>

        <section id="proof" className="v-section" aria-labelledby="v-proof-title">
          <p className="v-kicker">02 / The proof</p>
          <h2 id="v-proof-title" className="v-h2">A green build is not proof of equivalent output.</h2>
          <p className="v-lead">Exit 0 only says the process stopped politely. Evidence states stay explicit, and a repair has to survive every check before a dependency is called confirmed.</p>
          <div className="v-grid v-proof-grid">
            <div className="v-card v-state-card">
              <h3>Evidence ladder</h3>
              <dl className="v-states">
                <div><dt>observed</dt><dd>A direct fact: exit 127, unresolved tool, different hash, empty file list.</dd></div>
                <div><dt>suspected</dt><dd>Source passed, target failed consistently with a missing allowlisted tool. No repair has passed yet.</dd></div>
                <div><dt>confirmed-on-target</dt><dd>Set by verify only after every baseline, command, image, output and setup-delta check passes.</dd></div>
                <div><dt>unresolved</dt><dd>Missing or inconsistent evidence. Comparison stops or asks for a different capture.</dd></div>
                <div><dt>unsupported</dt><dd>Outside the v1 allowlist or supported workflow shape.</dd></div>
              </dl>
            </div>

            <div className="v-card v-proof-card">
              <div className="v-proof-head"><span>Verification ledger</span><span>verification_level: build-command</span></div>
              <table className="v-ledger">
                <thead><tr><th>Check</th><th>Result</th><th>Evidence</th></tr></thead>
                <tbody>
                  {LEDGER.map(([name, result, detail]) => (
                    <tr key={name}>
                      <th><code>{name}</code></th>
                      <td><span className={result === "PASS" ? "v-st v-pass" : result === "NO" ? "v-st v-no" : "v-st v-warn"}>{result}</span></td>
                      <td>{detail}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
              <pre className="v-reject" aria-label="Rejected empty-output repair">$ vestigium verify migration fixed-empty.json --patch candidate.patch --out final
<span className="v-code-bad">Verification: FAIL · exit 4</span>
[FAIL] declared_outputs_present: a declared output is missing or empty; an empty output directory cannot earn a repair
[FAIL] outputs_equivalent: repaired declared output 'site/dist' is empty (file_count=0)</pre>
            </div>
          </div>
        </section>

        <section id="patch" className="v-section" aria-labelledby="v-patch-title">
          <p className="v-kicker">03 / The patch</p>
          <h2 id="v-patch-title" className="v-h2">The diff is the deliverable.</h2>
          <p className="v-lead">A migration patch should be boring enough to review in a meeting. No YAML reserialization. No unrelated job churn.</p>
          <div className="v-grid v-patch-grid">
            <div className="v-principles">
              <div><strong>Two edits only.</strong><p>A literal runs-on change and one allowlisted setup block before the selected build step.</p></div>
              <div><strong>Proven applicable.</strong><p>git apply --check in a clean temporary copy, then apply, reparse and assert only intended steps changed.</p></div>
              <div><strong>Idempotent and non-destructive.</strong><p>A second proposal is empty. The user’s working tree is untouched by default.</p></div>
              <div><strong>Reviewable alternative.</strong><p>--fix image keeps the package step out of YAML and emits a reviewed image-recipe.sh instead.</p></div>
              <div className="v-hash-row"><span>site/dist/app.css · source = repaired</span><code>bf11294f977c72a424a20dcaf5a4a30edae2f1744d876418a561a2fa6852ee55</code></div>
              <div className="v-hash-row"><span>site/dist/index.html · source = repaired</span><code>8f8c892473b8b9326a6a74f061d8a84860afcd9f9f6a67b755b074034d4ebb47</code></div>
            </div>
            <div className="v-card v-diff-card">
              <div className="v-diff-head"><span>candidate.patch</span><span>sha256 97156317…</span></div>
              <pre className="v-code" aria-label="Candidate workflow patch">
                {PATCH_LINES.map(([kind, line], i) => (
                  <span key={i} className={`v-line v-${kind}`}><span className="v-ln">{String(i + 1).padStart(2, "0")}</span>{line}{"\n"}</span>
                ))}
              </pre>
            </div>
          </div>
        </section>

        <section id="pilot" className="v-section" aria-labelledby="v-pilot-title">
          <p className="v-kicker">04 / Honest status</p>
          <h2 id="v-pilot-title" className="v-h2">What v0.1 does not claim.</h2>
          <div className="v-grid v-grid-3">
            {TRUTH.map((item) => (
              <article className="v-card" key={item.badge}>
                <span className="v-badge">{item.badge}</span>
                <h3>{item.title}</h3>
                <p>{item.text}</p>
              </article>
            ))}
          </div>

          <div className="v-pilot" data-key="pilot">
            <div>
              <p className="v-kicker v-kicker-light">Try it or go deeper</p>
              <h2 className="v-h2 v-h2-light">Start free. Ask for hands-on proof if you need it.</h2>
              <p className="v-lead v-lead-light">The CLI solves one job locally. The pilot is a fixed-scope experiment for a real migration with a reproducible baseline and a controlled target environment.</p>
              <div className="v-actions">
                <a className="v-btn v-btn-orange" href={REPO}>View on GitHub</a>
                <a className="v-btn v-btn-light" href={RELEASE}>Download v0.1.0</a>
                <a className="v-text-link" href={REPORT}>Open the synthetic report →</a>
              </div>
            </div>
            <div className="v-pilot-box">
              <span className="v-badge v-badge-light">PILOT EXPERIMENT</span>
              <div className="v-price">$350 <span>fixed</span></div>
              <p>Up to three related jobs in one repository, one old/new Linux image pair and one revision of the patch. You get the diff, before/after report, rerun steps, manual-only verification workflow and rollback instructions.</p>
              <p>No customer has paid yet; this is a pricing hypothesis. A real GitHub Actions run needs separate approval.</p>
              <div className="v-actions">
                <a className="v-btn v-btn-orange" href={PILOT}>Request a pilot</a>
                <a className="v-text-link v-text-link-light" href={`${REPO}/blob/main/docs/pilot.md`}>Scope &amp; terms →</a>
              </div>
            </div>
          </div>
        </section>
      </div>

      <footer className="v-footer">
        <div className="v-wrap v-footer-grid">
          <div>
            <div className="v-footer-brand">
              <svg width="22" height="22" viewBox="0 0 24 24" aria-hidden="true"><rect width="24" height="24" rx="6" fill="#f54e00"/><path d="M6.5 7.5h11M6.5 12h7.5M6.5 16.5h11" stroke="#f7f7f4" strokeWidth="2" strokeLinecap="square"/></svg>
              <span>Vestigium</span>
            </div>
            <p>A local Rust CLI for migrating one GitHub Actions Linux build job with reviewable evidence and verified outputs.</p>
          </div>
          <div>
            <h3>Product</h3>
            <a href={REPO}>GitHub repository</a>
            <a href={RELEASE}>Release v0.1.0</a>
            <a href={REPORT}>Example report</a>
            <a href={`${REPO}/blob/main/STATUS.md`}>Status &amp; test counts</a>
          </div>
          <div>
            <h3>Evidence</h3>
            <a href={`${REPO}/blob/main/docs/schema.md`}>Data schema</a>
            <a href={`${REPO}/blob/main/docs/decisions.md`}>Decisions</a>
            <a href={`${REPO}/blob/main/docs/marketing/devto-blog-post.md`}>dev.to article</a>
            <a href={`${REPO}/blob/main/docs/design.md`}>Landing design system</a>
          </div>
          <div>
            <h3>Pilot</h3>
            <a href={PILOT}>Request a pilot</a>
            <a href={`${REPO}/blob/main/docs/pilot.md`}>Scope &amp; pricing hypothesis</a>
            <a href={`${REPO}/blob/main/docs/marketing/funnel.md`}>Marketing funnel</a>
            <a href={`${REPO}/blob/main/THIRD_PARTY.md`}>Third-party inventory</a>
          </div>
        </div>
        <div className="v-wrap v-footer-bottom">
          <span>© 2026 Roshan · Vestigium v0.1.0 · MIT · No customer has paid and no paid demand is claimed.</span>
          <span>Adapted from the 21st “AI Voice Agent Landing Page” template by Kedhareswer Naidu (MIT).</span>
        </div>
      </footer>
    </div>
  )
}

export default function App() {
  return (
    <div>
      <CairnAgentsLanding
        brand="Vestigium"
        nav={[
          { label: "The failure", href: "#failure" },
          { label: "The proof", href: "#proof" },
          { label: "The patch", href: "#patch" },
          { label: "Example report", href: REPORT },
          { label: "Pilot", href: "#pilot" },
        ]}
        login={null}
        action={{ label: "GitHub", href: REPO }}
        announcement={{ label: "v0.1.0 · 61 tests passing", href: RELEASE }}
        title={"Trace the build.\nProve the move."}
        subtitle="A local Rust CLI for moving one GitHub Actions Linux build job to a new runner. It captures source and target, separates observed facts from suspected dependencies, and refuses to call the repair verified until the output hashes agree."
        primaryAction={{ label: "See the proof", href: "#proof" }}
        scenarios={VESTIGIUM_SCENARIOS}
        liveCalls={null}
        logos={null}
        canvas={null}
        call={null}
        stats={VESTIGIUM_STATS}
        quotes={null}
        cta={null}
        footer={null}
        images={{ hero: "", canvas: "", call: "", cta: "" }}
        palette={VESTIGIUM_PALETTE}
        scheme="light"
      />
      <VestigiumSections />
    </div>
  )
}
