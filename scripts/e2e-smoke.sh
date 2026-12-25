#!/usr/bin/env bash
# End-to-end smoke test used by `make check`.
# Uses a fresh directory whose path contains spaces and exercises the installed
# binary shape: init -> capture -> compare -> propose -> capture repaired -> verify,
# plus offline report checks, rerun/preserve behavior and review from a fresh dir.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN="${VESTIGIUM_BIN:-$ROOT/target/debug/vestigium}"
[ -x "$BIN" ] || { echo "smoke error: binary missing at $BIN; run cargo build --locked --offline" >&2; exit 1; }

for tool in bash mkdir git rsync; do
  command -v "$tool" >/dev/null 2>&1 || { echo "smoke error: missing prerequisite '$tool'" >&2; exit 1; }
done

TMP="$(mktemp -d "${TMPDIR:-/tmp}/vestigium smoke.XXXXXX")"
trap 'rm -rf "$TMP"' EXIT
REPO="$TMP/repo with spaces"
mkdir -p "$REPO"
cp -R "$ROOT/examples/static-site/." "$REPO/"
(
  cd "$REPO"
  git init -q
  git config user.email smoke@example.invalid
  git config user.name "Vestigium Smoke"
  git add .
  git commit -qm "sample static site"
)

WITH="$TMP/bin with rsync"
WITHOUT="$TMP/bin without rsync"
mkdir -p "$WITH" "$WITHOUT"
for tool in bash mkdir git; do
  ln -s "$(command -v "$tool")" "$WITH/$tool"
  ln -s "$(command -v "$tool")" "$WITHOUT/$tool"
done
cp "$(command -v rsync)" "$WITH/rsync"
chmod 755 "$WITH/rsync"

OUT="$TMP/output with spaces"
mkdir -p "$OUT"
cd "$REPO"

"$BIN" init --workflow .github/workflows/pages.yml --job deploy --step 4 --output-dir site/dist >/dev/null
env PATH="$WITH" VESTIGIUM_RUNNER_KIND=emulated VESTIGIUM_IMAGE_ID=emulated:ubuntu-24.04 VESTIGIUM_SYNTHETIC=1 \
  "$BIN" capture --role source --out "$OUT/old.json" -- bash site/build.sh >/dev/null
set +e
env PATH="$WITHOUT" VESTIGIUM_RUNNER_KIND=emulated VESTIGIUM_IMAGE_ID=emulated:ubuntu-24.04 VESTIGIUM_SYNTHETIC=1 \
  "$BIN" capture --role target --out "$OUT/new.json" -- bash site/build.sh >/dev/null
TARGET_EXIT=$?
set -e
[ "$TARGET_EXIT" -ne 0 ] || { echo "smoke error: target unexpectedly succeeded" >&2; exit 1; }

"$BIN" compare "$OUT/old.json" "$OUT/new.json" --out "$OUT/migration" >/dev/null
# Rerun/preserve: a user note in the Vestigium report dir must survive propose.
echo "user note stays" > "$OUT/migration/user-note.txt"
"$BIN" propose "$OUT/migration" --target ubuntu-26.04 --out "$OUT/candidate.patch" >/dev/null
[ "$(cat "$OUT/migration/user-note.txt")" = "user note stays" ] || { echo "smoke error: user note changed" >&2; exit 1; }
[ -s "$OUT/candidate.patch" ] || { echo "smoke error: candidate patch is empty" >&2; exit 1; }

env PATH="$WITH" VESTIGIUM_RUNNER_KIND=emulated VESTIGIUM_IMAGE_ID=emulated:ubuntu-24.04 VESTIGIUM_SYNTHETIC=1 \
  "$BIN" capture --role repaired --out "$OUT/fixed.json" -- bash site/build.sh >/dev/null
"$BIN" verify "$OUT/migration" "$OUT/fixed.json" --patch "$OUT/candidate.patch" --out "$OUT/final" >/dev/null

check_report() {
  local html="$1"
  [ -f "$html" ] || { echo "smoke error: report missing: $html" >&2; exit 1; }
  if grep -Eq '<script|<link|<iframe|src=|@import|url\(|https?://' "$html"; then
    echo "smoke error: report contains a script/external reference: $html" >&2
    exit 1
  fi
  if grep -Fq "$TMP" "$html" || grep -Fq "$ROOT" "$html" || grep -Eq 'ghp_[A-Za-z0-9_]+' "$html"; then
    echo "smoke error: report leaked a local path or credential marker: $html" >&2
    exit 1
  fi
  grep -q 'SUPPORTED\|not an actual hosted-runner\|build-command evidence' "$html" || {
    echo "smoke error: report does not state its build-command verification level: $html" >&2
    exit 1
  }
}
check_report "$OUT/final/report.html"

# Review from a fresh directory: no repo or .vestigium config is present.
REVIEW="$TMP/fresh review dir"
mkdir -p "$REVIEW"
cp -R "$OUT/migration" "$REVIEW/migration copy"
cp "$OUT/fixed.json" "$OUT/candidate.patch" "$REVIEW/"
(
  cd "$REVIEW"
  "$BIN" verify "migration copy" "fixed.json" --patch "candidate.patch" --out "review report" >/dev/null
  check_report "review report/report.html"
)

echo "E2E SMOKE: PASS (fresh directory with spaces: $TMP)"
