#!/usr/bin/env bash
# Extract structured line items and totals directly from a real PDF invoice.
# Binaries: lattach, lmsg, lschema, lchat, ltext
# Usage: ./examples/08-pdf-invoice.sh [PDF_FILE]
set -euo pipefail

export LLMUTILS_MODEL="${LLMUTILS_MODEL:-gpt-4o-mini}"
dir="$(dirname "$0")"
pdf="${1:-$dir/data/invoice.pdf}"

lattach "$pdf" \
    | lmsg "Extract the vendor, invoice number, line items, and total from this PDF invoice." \
    | lschema "$dir/schemas/invoice.schema.json" \
    | lchat --request \
    | ltext \
    | jq .
