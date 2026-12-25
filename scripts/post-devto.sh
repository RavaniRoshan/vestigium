#!/usr/bin/env bash
# Publish docs/marketing/devto-blog-post.md to dev.to via the public API.
# Usage:
#   bash scripts/post-devto.sh --dry-run
#   DEVTO_API_KEY=... bash scripts/post-devto.sh
# The API key is read only from the environment and is never written to disk.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DRY_RUN=0
ARTICLE="$ROOT/docs/marketing/devto-blog-post.md"
if [ "${1:-}" = "--dry-run" ]; then
  DRY_RUN=1
elif [ -n "${1:-}" ]; then
  ARTICLE="$1"
fi
if [ "${2:-}" = "--dry-run" ]; then
  DRY_RUN=1
fi

if [ "$DRY_RUN" -eq 0 ] && [ -z "${DEVTO_API_KEY:-}" ]; then
  echo "error: DEVTO_API_KEY is not set." >&2
  echo "next: create a dev.to API key (Settings -> Extensions -> DEV API keys), then run:" >&2
  echo "  DEVTO_API_KEY=<key> bash scripts/post-devto.sh" >&2
  exit 2
fi
[ -f "$ARTICLE" ] || { echo "error: article not found: $ARTICLE" >&2; exit 2; }

python3 - "$ARTICLE" "$DRY_RUN" <<'PY'
import json
import os
import re
import sys
import urllib.error
import urllib.request

article_path, dry_run = sys.argv[1], sys.argv[2] == "1"
text = open(article_path, encoding="utf-8").read()
m = re.match(r"^---\n(.*?)\n---\n(.*)$", text, re.S)
if not m:
    print("error: article needs YAML front matter with title, description and tags", file=sys.stderr)
    sys.exit(2)
meta = {}
for line in m.group(1).splitlines():
    if ":" in line:
        k, v = line.split(":", 1)
        meta[k.strip()] = v.strip()
body = m.group(2).strip() + "\n"

def unquote(v):
    v = v.strip()
    if len(v) >= 2 and v[0] == v[-1] and v[0] in "\"'":
        return v[1:-1]
    return v

title = unquote(meta.get("title", ""))
description = unquote(meta.get("description", ""))
tags = [t.strip() for t in unquote(meta.get("tags", "")).split(",") if t.strip()]
if not title or not body:
    print("error: article title/body is empty", file=sys.stderr)
    sys.exit(2)

payload = {
    "article": {
        "title": title,
        "body_markdown": body,
        "description": description,
        "tags": tags,
        "published": True,
    }
}
if dry_run:
    print("DRY RUN: no request sent")
    print("title:", title)
    print("tags:", ", ".join(tags))
    print("body_chars:", len(body))
    print("endpoint: POST https://dev.to/api/articles")
    sys.exit(0)

req = urllib.request.Request(
    "https://dev.to/api/articles",
    data=json.dumps(payload).encode("utf-8"),
    headers={
        "Content-Type": "application/json",
        "api-key": os.environ["DEVTO_API_KEY"],
        "Accept": "application/vnd.forem.api-v1+json",
    },
    method="POST",
)
try:
    with urllib.request.urlopen(req, timeout=60) as resp:
        result = json.load(resp)
except urllib.error.HTTPError as e:
    body_text = e.read().decode("utf-8", "replace")[:800]
    print(f"error: dev.to returned HTTP {e.code}: {body_text}", file=sys.stderr)
    sys.exit(1)
except urllib.error.URLError as e:
    print(f"error: could not reach dev.to: {e}", file=sys.stderr)
    sys.exit(1)
print("Published:", result.get("url", "(no url in response)"))
print("id:", result.get("id", "unknown"))
PY
