#!/usr/bin/env bash
# Batch-embed all movie genre descriptions from movie-genres.json in one lembed --lines call.
# Binaries: lembed
# Usage: ./examples/13-embed-batch.sh
set -euo pipefail

export LEMBED_MODEL="${LEMBED_MODEL:-text-embedding-3-small}"
dir="$(dirname "$0")"

jq -r '.genres[] | "\(.name): \(.description) (e.g. \(.examples | join(", ")))"' "$dir/data/movie-genres.json" \
    | lembed --lines \
    | jq '{model, count: (.data | length), dimensions: (.data[0].embedding | length)}'
