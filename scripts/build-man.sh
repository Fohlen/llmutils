#!/usr/bin/env bash
# Compile all Pandoc Markdown sources in man/*.1.md to roff man pages (man/*.1).
set -euo pipefail

if ! command -v pandoc >/dev/null 2>&1; then
  echo "build-man.sh: pandoc not found in PATH" >&2
  exit 1
fi

dir="$(cd "$(dirname "$0")/.." && pwd)/man"
for src in "$dir"/*.1.md; do
  out="${src%.md}"
  pandoc -s -f markdown-smart -t man "$src" -o "$out"
done
