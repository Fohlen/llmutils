#!/usr/bin/env bash
# Review a Rust diff into structured JSON findings using rust_review.schema.json.
# Binaries: lmsg, lschema, lchat, ltext
# Usage: ./examples/05-pr-review-json.sh   (or: git diff | ./examples/05-pr-review-json.sh)
set -euo pipefail

export LLMUTILS_MODEL="${LLMUTILS_MODEL:-gpt-4o-mini}"
dir="$(dirname "$0")"

if [ -t 0 ]; then
    git diff v0.2.0..v0.3.0 -- src/attach.rs
else
    cat
fi \
    | lmsg -r system "Review this Rust diff for bugs, edge cases, and security issues." \
    | lschema "$dir/schemas/rust_review.schema.json" \
    | lchat --request \
    | ltext \
    | jq .
