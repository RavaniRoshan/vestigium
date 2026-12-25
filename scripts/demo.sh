#!/usr/bin/env bash
# First runnable demo: emulates a source runner with rsync, a target runner
# without rsync, and a restored target. Only temporary executable directories
# are manipulated; no system package is removed.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN="${VESTIGIUM_BIN:-$ROOT/target/debug/vestigium}"

die() { echo "demo error: $*" >&2; exit 1; }
for tool in bash mkdir git rsync python3; do
  command -v "$tool" >/dev/null 2>&1 || die "required demo prerequisite '$tool' is missing. Install rsync, git, python3 and make first."
done
[ -x "$BIN" ] || die "vestigium binary not found at $BIN. Run 'make demo' (or 'cargo build --locked --offline') first."

mkdir -p "$ROOT/demo-out"
DEMO="$(mktemp -d "$ROOT/demo-out/fresh run.XXXXXX")"
REPO="$DEMO/repo with spaces"
mkdir -p "$REPO"
cp -R "$ROOT/examples/static-site/." "$REPO/"

(
  cd "$REPO"
  git init -q
  git config user.email demo@example.invalid
  git config user.name "Vestigium Demo"
  git add .
  git commit -qm "sample static site"
)

WITH="$DEMO/tools with rsync"
WITHOUT="$DEMO/tools without rsync"
mkdir -p "$WITH" "$WITHOUT"
for tool in bash mkdir git; do
  src="$(command -v "$tool")"
  ln -s "$src" "$WITH/$tool"
  ln -s "$src" "$WITHOUT/$tool"
done
# Use a real copy of the installed rsync for the source/restored runs.
cp "$(command -v rsync)" "$WITH/rsync"
chmod 755 "$WITH/rsync"

# Explicitly marked as an emulation. The controlled PATH only exists inside
# these demo processes; no system executable is removed.
COMMON_ENV=(VESTIGIUM_RUNNER_KIND=emulated VESTIGIUM_IMAGE_ID=emulated:ubuntu-24.04 VESTIGIUM_SYNTHETIC=1)

cd "$REPO"
echo "== 1. init (one-based step 4 resolves to the build step) =="
"$BIN" init --workflow .github/workflows/pages.yml --job deploy --step 4 --output-dir site/dist

echo
echo "== 2. source capture (controlled PATH containing real rsync) =="
env PATH="$WITH" "${COMMON_ENV[@]}" "$BIN" capture --role source --out "$DEMO/old.json" -- bash site/build.sh

echo
echo "== 3. target capture (controlled PATH without rsync; emulated failure) =="
set +e
env PATH="$WITHOUT" "${COMMON_ENV[@]}" "$BIN" capture --role target --out "$DEMO/new.json" -- bash site/build.sh
TARGET_EXIT=$?
set -e
if [ "$TARGET_EXIT" -eq 0 ]; then
  die "expected the emulated target build to fail without rsync, but it exited 0"
fi
echo "Target build exited $TARGET_EXIT (expected non-zero)."

echo
echo "== 4. compare =="
"$BIN" compare "$DEMO/old.json" "$DEMO/new.json" --out "$DEMO/migration"

echo
echo "== 5. propose: plain-text diff (also saved as candidate.patch) =="
"$BIN" propose "$DEMO/migration" --target ubuntu-26.04 --out "$DEMO/candidate.patch"
echo "--- candidate.patch ---"
cat "$DEMO/candidate.patch"
echo "--- end candidate.patch ---"

echo
echo "== 6. repaired target capture (rsync restored in the controlled PATH) =="
env PATH="$WITH" "${COMMON_ENV[@]}" "$BIN" capture --role repaired --out "$DEMO/fixed.json" -- bash site/build.sh

echo
echo "== 7. site file hashes from the run records =="
python3 - "$DEMO/old.json" "$DEMO/fixed.json" <<'PY'
import json, sys

def show(label, path):
    record = json.load(open(path))
    print(f"{label}:")
    for out in record.get("declared_outputs", []):
        for f in out.get("files", []):
            print(f"  {out['path']}/{f['path']} sha256={f['sha256']} size={f['size']}")

show("source", sys.argv[1])
show("repaired", sys.argv[2])
PY

echo
echo "== 8. verify (build-command evidence; no hosted-runner badge) =="
"$BIN" verify "$DEMO/migration" "$DEMO/fixed.json" --patch "$DEMO/candidate.patch" --out "$DEMO/final"

echo
echo "Vestigium demo report: $DEMO/final/report.html"
echo "Plain-text diff: $DEMO/candidate.patch"
echo "Migration report: $DEMO/migration/report.html"
echo "Demo workspace: $DEMO"
