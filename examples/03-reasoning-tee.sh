#!/usr/bin/env bash
# Tee a single raw lchat stream into lthink (reasoning), lmeta (usage/finish), and ltext (answer).
# Binaries: lchat, lthink, lmeta, ltext
# Usage: ./examples/03-reasoning-tee.sh [OPENRESPONSES_JSON]
set -euo pipefail

export LLMUTILS_MODEL="${LLMUTILS_MODEL:-gpt-4o-mini}"
request_file="${1:-$(dirname "$0")/requests/reasoning_calc.json}"

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

lchat --request < "$request_file" > "$tmp/raw.out"

echo "=== Thinking ==="
lthink < "$tmp/raw.out" || true

echo "=== Answer ==="
ltext < "$tmp/raw.out"

echo "=== Meta ==="
lmeta --pretty-print < "$tmp/raw.out"
