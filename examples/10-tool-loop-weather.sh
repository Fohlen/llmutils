#!/usr/bin/env bash
# End-to-end tool-use loop using ltools, lcalls, and the keyless Open-Meteo API.
# Binaries: lmsg, ltools, lchat, lcalls, ltext
# Usage: ./examples/10-tool-loop-weather.sh [QUESTION]
set -euo pipefail

export LLMUTILS_MODEL="${LLMUTILS_MODEL:-gpt-4o-mini}"
dir="$(dirname "$0")"
question="${1:-What is the current weather in Berlin (52.52, 13.41)?}"

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

lmsg "$question" | ltools "$dir/tools/open_meteo.json" > "$tmp/req.json"
lchat --request < "$tmp/req.json" > "$tmp/resp1.raw"

call="$(lcalls < "$tmp/resp1.raw" | head -n 1)"
if [ -z "$call" ]; then
    ltext < "$tmp/resp1.raw"
    exit 0
fi

call_id="$(jq -r '.call_id' <<< "$call")"
name="$(jq -r '.name' <<< "$call")"
args="$(jq -c '.arguments' <<< "$call")"
lat="$(jq -r '.arguments.latitude' <<< "$call")"
lon="$(jq -r '.arguments.longitude' <<< "$call")"

echo "-> tool call: $name($args)" >&2
weather="$(curl -sS "https://api.open-meteo.com/v1/forecast?latitude=${lat}&longitude=${lon}&current_weather=true")"

ltools --call "$call_id" "$name" "$args" --result "$call_id" "$weather" < "$tmp/req.json" \
    | lchat --request \
    | ltext
