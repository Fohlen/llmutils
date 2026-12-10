#!/usr/bin/env bash
# Compile all scdoc sources in man/*.1.scd to roff man pages (man/*.1).
set -euo pipefail

if ! command -v scdoc >/dev/null 2>&1; then
  echo "build-man.sh: scdoc not found in PATH" >&2
  exit 1
fi

dir="$(cd "$(dirname "$0")/.." && pwd)/man"
for src in "$dir"/*.1.scd; do
  out="${src%.scd}"
  scdoc < "$src" > "$out"
done
