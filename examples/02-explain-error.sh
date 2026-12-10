#!/usr/bin/env bash
# Explain a failing command or compiler/runtime error and suggest a minimal fix.
# Binaries: lchat, ltext
# Usage:
#   cargo test 2>&1 | ./examples/02-explain-error.sh
#   ./examples/02-explain-error.sh ls /nonexistent-path
set -euo pipefail

export LLMUTILS_MODEL="${LLMUTILS_MODEL:-gpt-4o-mini}"

err_output=""
if [ "$#" -gt 0 ]; then
    err_output="$("$@" 2>&1 || true)"
elif [ ! -t 0 ]; then
    err_output="$(cat)"
fi
if [ -z "$err_output" ]; then
    err_output="error[E0382]: borrow of moved value: \`s\` (value moved into closure here, value borrowed here after move)"
fi

printf '%s\n' "$err_output" \
    | lchat "Explain the root cause concisely and show the minimal fix." \
    | ltext
