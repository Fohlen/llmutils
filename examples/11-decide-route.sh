#!/usr/bin/env bash
# Route and score an airport record (or piped text) using ldecide (OpenAI or TypeSafe Jev).
# Binaries: ldecide
# Usage:
#   ./examples/11-decide-route.sh
#   LDECIDE_PROVIDER=jev ./examples/11-decide-route.sh
set -euo pipefail

dir="$(dirname "$0")"

item=""
if [ ! -t 0 ]; then
    item="$(cat)"
fi
if [ -z "$item" ]; then
    item="$(jq -c '.airports[0]' "$dir/data/airports.json")"
fi

printf '%s\n' "$item" \
    | ldecide \
        --predicate "Is this airport located in Europe?" \
        --choice "americas,europe,middle_east,asia_pacific" "Which region is this airport in?" \
        --score "regional,major_hub,mega_hub" "Classify hub tier." \
    | jq .
