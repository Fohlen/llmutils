#!/usr/bin/env bash
# Generate a reusable -K/--flags profile from `lmodels --raw | lflags` and verify with --dry-run.
# Binaries: lmodels, lflags, lchat
# Usage:
#   ./examples/15-generate-profile.sh gpt-4o-mini
#   ./examples/15-generate-profile.sh gpt-4o-mini ~/.config/llmutils/gpt4o-mini.flags
set -euo pipefail

model="${1:-${LLMUTILS_MODEL:-gpt-4o-mini}}"
out_file="${2:-}"

tmp=""
if [ -z "$out_file" ]; then
    tmp="$(mktemp)"
    trap 'rm -f "$tmp"' EXIT
    out_file="$tmp"
else
    mkdir -p "$(dirname "$out_file")"
fi

lmodels --raw | lflags "$model" > "$out_file"

echo "=== Generated $out_file ==="
cat "$out_file"
echo ""
echo "=== Dry-run verification ==="
lchat -K "$out_file" --dry-run "Hello from a reusable profile"
