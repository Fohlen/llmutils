#!/usr/bin/env bash
# Attach multiple source files for a cross-file architecture & error-handling review.
# Binaries: lattach, lmsg, lschema, lchat, ltext
# Usage: ./examples/09-multi-file-review.sh [FILE...]
set -euo pipefail

export LLMUTILS_MODEL="${LLMUTILS_MODEL:-gpt-4o-mini}"
dir="$(dirname "$0")"
repo="$(cd "$dir/.." && pwd)"

if [ "$#" -gt 0 ]; then
    files=("$@")
else
    files=("$repo/src/http.rs" "$repo/src/config.rs")
fi

lattach "${files[@]}" \
    | lmsg "Review these Rust modules together for error-handling, retry, or config mismatches." \
    | lschema "$dir/schemas/rust_review.schema.json" \
    | lchat --request \
    | ltext \
    | jq .
