#!/usr/bin/env bash
# Extract unstructured invoice text into strict JSON, then project line items to CSV via jq.
# Binaries: lmsg, lschema, lchat, ltext
# Usage: ./examples/06-extract-csv.sh [INVOICE_FILE]
set -euo pipefail

export LLMUTILS_MODEL="${LLMUTILS_MODEL:-gpt-4o-mini}"
dir="$(dirname "$0")"
invoice_file="${1:-$dir/data/sample_invoice.txt}"

if [ -t 0 ]; then
    cat "$invoice_file"
else
    cat
fi \
    | lmsg -r system "Extract the vendor, invoice number, line items, and total." \
    | lschema "$dir/schemas/invoice.schema.json" \
    | lchat --request \
    | ltext \
    | jq -r '["description","qty","unit_price_eur"], (.items[] | [.description, .qty, .unit_price_eur]) | @csv'
