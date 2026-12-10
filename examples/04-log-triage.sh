#!/usr/bin/env bash
# Triage application logs into a strict, CI-ready JSON incident report.
# Binaries: lmsg, lschema, lchat, ltext
# Usage: ./examples/04-log-triage.sh [LOG_FILE]   (or: tail -n 100 app.log | ./examples/04-log-triage.sh)
set -euo pipefail

export LLMUTILS_MODEL="${LLMUTILS_MODEL:-gpt-4o-mini}"
dir="$(dirname "$0")"
log_input="${1:-$dir/data/sample_app.log}"

log_text=""
if [ ! -t 0 ]; then
    log_text="$(cat)"
fi
if [ -z "$log_text" ]; then
    log_text="$(cat "$log_input")"
fi

printf '%s\n' "$log_text" \
    | lmsg -r system "Triage the incident logs and identify the primary failure." \
    | lschema "$dir/schemas/log_triage.schema.json" \
    | lchat --request \
    | ltext \
    | jq .
