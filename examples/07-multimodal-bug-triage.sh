#!/usr/bin/env bash
# Diagnose a real Mozilla Firefox UI bug from its screenshot + bug report into strict JSON.
# Binaries: lattach, lmsg, lschema, lchat, ltext
# Usage: ./examples/07-multimodal-bug-triage.sh [IMAGE_FILE] [REPORT_FILE]
set -euo pipefail

export LLMUTILS_MODEL="${LLMUTILS_MODEL:-gpt-4o-mini}"
dir="$(dirname "$0")"
img="${1:-$dir/data/mozilla_bug_396548.png}"
report="${2:-$dir/data/mozilla_bug_396548.txt}"

lattach "$img" "$report" \
    | lmsg "Diagnose the UI bug shown in the screenshot and report." \
    | lschema "$dir/schemas/bug_report.schema.json" \
    | lchat --request \
    | ltext \
    | jq .
