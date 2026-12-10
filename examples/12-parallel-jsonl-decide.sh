#!/usr/bin/env bash
# Fan out JSONL records from airports.json in parallel via xargs -0 -P 8 into ldecide.
# Binaries: ldecide
# Usage: ./examples/12-parallel-jsonl-decide.sh [LIMIT]
set -euo pipefail

dir="$(dirname "$0")"
limit="${1:-8}"

jq -c ".airports[:${limit}][]" "$dir/data/airports.json" \
    | tr '\n' '\0' \
    | xargs -0 -P 8 -n 1 ldecide --predicate "Is this airport located in Europe?" \
    | jq -c .
