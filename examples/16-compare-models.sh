#!/usr/bin/env bash
# Compare multiple models or -K .flags profiles side-by-side on the same prompt with lmeta audit.
# Binaries: lchat, ltext, lmeta
# Usage:
#   ./examples/16-compare-models.sh examples/prompts/riddle.txt gpt-4o-mini claude-haiku-5.5 gemini-3.1-flash-lite
#   ./examples/16-compare-models.sh examples/prompts/riddle.txt openai.flags anthropic.flags ollama.flags
set -euo pipefail

dir="$(dirname "$0")"
prompt_file="${1:-$dir/prompts/riddle.txt}"
shift || true

if [ "$#" -gt 0 ]; then
    targets=("$@")
else
    targets=("gpt-4o-mini" "gemini-3.1-flash-lite" "claude-haiku-5.5")
fi

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

for target in "${targets[@]}"; do
    echo "========================================"
    echo "Target: $target"
    echo "========================================"
    start_s="$SECONDS"
    if [ -f "$target" ]; then
        lchat -K "$target" < "$prompt_file" > "$tmp/raw.out"
    else
        lchat -m "$target" < "$prompt_file" > "$tmp/raw.out"
    fi
    elapsed=$((SECONDS - start_s))

    ltext < "$tmp/raw.out"
    echo "--- Meta (${elapsed}s) ---"
    lmeta < "$tmp/raw.out" | jq -c '{model, finish_reason, usage}'
    echo ""
done
