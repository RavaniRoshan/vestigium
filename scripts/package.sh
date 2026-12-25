#!/usr/bin/env bash
# Build the installable Linux x86_64 tarball and its checksums.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
[ -n "$VERSION" ] || { echo "package error: could not read version from Cargo.toml" >&2; exit 1; }
[ "$(uname -s)" = "Linux" ] || { echo "package error: Linux is required" >&2; exit 1; }
[ "$(uname -m)" = "x86_64" ] || { echo "package error: x86_64 is required for this package" >&2; exit 1; }

cargo build --release --locked --offline
BIN="$ROOT/target/release/vestigium"
[ -x "$BIN" ] || { echo "package error: release binary missing at $BIN" >&2; exit 1; }

NAME="vestigium-${VERSION}-linux-x86_64"
DIST="$ROOT/dist"
STAGE="$DIST/.stage-$NAME"
PKG="$DIST/$NAME"
rm -rf "$STAGE" "$PKG"
mkdir -p "$STAGE/docs"
install -m 0755 "$BIN" "$STAGE/vestigium"
cp README.md LICENSE CHANGELOG.md "$STAGE/"
cp docs/schema.md docs/decisions.md docs/pilot.md "$STAGE/docs/"
cat > "$STAGE/INSTALL.txt" <<EOF
Vestigium ${VERSION} (Linux x86_64)

Install for the current user:
  install -m 0755 vestigium "\$HOME/.local/bin/vestigium"
  export PATH="\$HOME/.local/bin:\$PATH"

Or system-wide (as root):
  sudo install -m 0755 vestigium /usr/local/bin/vestigium

Uninstall:
  rm -f "\$HOME/.local/bin/vestigium"   # or /usr/local/bin/vestigium

Verify the binary:
  ./vestigium --version
  ./vestigium --help
EOF
mv "$STAGE" "$PKG"
(
  cd "$DIST"
  tar -czf "$NAME.tar.gz" "$NAME"
)
(
  cd "$DIST"
  sha256sum "$NAME.tar.gz" > "$NAME.tar.gz.sha256"
  sha256sum "$PKG/vestigium" > "$NAME.vestigium.sha256"
)
echo "Package directory: $PKG"
echo "Artifact: $DIST/$NAME.tar.gz"
echo "Checksum file: $DIST/$NAME.tar.gz.sha256"
cat "$DIST/$NAME.tar.gz.sha256"
