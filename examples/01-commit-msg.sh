#!/usr/bin/env bash
# Generate a concise Conventional Commit message from a git diff.
# Binaries: lmsg, lchat, ltext
# Usage: ./examples/01-commit-msg.sh   (or: git diff | ./examples/01-commit-msg.sh)
set -euo pipefail

export LLMUTILS_MODEL="${LLMUTILS_MODEL:-gpt-4o-mini}"

diff_input=""
if [ ! -t 0 ]; then
    diff_input="$(cat)"
fi
if [ -z "$diff_input" ]; then
    diff_input="$(git diff --staged)"
fi
if [ -z "$diff_input" ]; then
    diff_input="$(git diff v0.2.0..v0.3.0 --stat)"
fi

printf '%s\n' "$diff_input" \
    | lmsg -r system "Write a single-line Conventional Commit message (<= 72 chars). Output only the message." \
    | lchat --request \
    | ltext
