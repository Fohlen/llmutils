#!/usr/bin/env bash
# Mini-RAG: embed movie-genres.json, rank top-3 by cosine similarity, and answer via lchat.
# Binaries: lembed, lmsg, lchat, ltext
# Usage: ./examples/14-semantic-rag.sh [QUERY]
set -euo pipefail

export LEMBED_MODEL="${LEMBED_MODEL:-text-embedding-3-small}"
export LLMUTILS_MODEL="${LLMUTILS_MODEL:-gpt-4o-mini}"
dir="$(dirname "$0")"
query="${1:-A tense whodunit with clues, suspects, and a surprising twist}"

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

jq -r '.genres[] | "\(.name): \(.description) (e.g. \(.examples | join(", ")))"' "$dir/data/movie-genres.json" > "$tmp/docs.txt"
lembed --lines < "$tmp/docs.txt" > "$tmp/corpus.json"
lembed "$query" > "$tmp/query.json"

top_k="$(python3 - "$tmp/docs.txt" "$tmp/corpus.json" "$tmp/query.json" <<'PY'
import json, math, sys
docs = open(sys.argv[1]).read().splitlines()
corpus = [d["embedding"] for d in json.load(open(sys.argv[2]))["data"]]
q = json.load(open(sys.argv[3]))["data"][0]["embedding"]
cos = lambda a, b: sum(x * y for x, y in zip(a, b)) / (math.hypot(*a) * math.hypot(*b))
ranked = sorted(zip(docs, corpus), key=lambda p: cos(q, p[1]), reverse=True)[:3]
print("\n".join(f"- {doc}" for doc, _ in ranked))
PY
)"

printf 'Matching genres:\n%s\n' "$top_k" \
    | lmsg -r system "Recommend 2 genres and movies based ONLY on the retrieved context." \
    | lmsg "User request: $query" \
    | lchat --request \
    | ltext
