#!/usr/bin/env bash
set -euo pipefail

# Tiny static-site build. The only non-coreutils tool is rsync.
src="${VESTIGIUM_SITE_SRC:-site/src}"
out="${VESTIGIUM_SITE_OUT:-site/dist}"
mkdir -p "$out"
rsync -a --delete "$src/" "$out"/
