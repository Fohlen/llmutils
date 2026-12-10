# Retrieval-Augmented Generation (RAG)

## What is RAG and why use it?

Language models only know what was in their training data. When you need answers grounded in **private documents**, **up-to-date facts**, or a **large knowledge base**, you have two problems:

1. Retraining or fine-tuning a model on changing data is slow and expensive.
2. Stuffing an entire document collection into every prompt hits context limits, slows down inference, and increases cost.

**Retrieval-Augmented Generation (RAG)** solves this by separating *search* from *generation*: before calling the chat model, you retrieve only the few passages most relevant to the user's question and inject them into the prompt as context.

## How it works

A RAG pipeline has three small stages that map naturally to Unix tools:

1. **Embed (index)** — Convert each document chunk and the user's query into dense numeric vectors using `lembed`. Texts with similar meaning produce vectors that point in a similar direction.
2. **Retrieve (rank)** — Score each document vector against the query vector (for example with cosine similarity) and keep the top-$k$ matches.
3. **Augment & generate** — Pass those retrieved passages into `lmsg` alongside the user's question, instruct the model to answer from the provided context, and run `lchat --request | ltext`.

## Walkthrough

Below is the core flow from [`examples/14-semantic-rag.sh`](../examples/14-semantic-rag.sh).

### 1. Embed your corpus and query

Put one document per line in `docs.txt` and batch-embed them with `lembed --lines`, then embed the user's query:

```bash
export LEMBED_MODEL=text-embedding-3-small
export LLMUTILS_MODEL=gpt-4o-mini

query="A tense whodunit with clues, suspects, and a surprising twist"

lembed --lines < docs.txt > corpus.json
lembed "$query" > query.json
```

### 2. Rank the top-$k$ matches

Compare the query embedding against each document embedding with cosine similarity using `jq` and keep the top 3 lines:

```bash
top_k="$(jq -rn --rawfile docs docs.txt --slurpfile corpus corpus.json --slurpfile query query.json '
  def dot($a; $b): [range($a | length) | $a[.] * $b[.]] | add;
  def norm($v): dot($v; $v) | sqrt;
  def cos($a; $b): dot($a; $b) / (norm($a) * norm($b));

  ($docs | rtrimstr("\n") | split("\n")) as $lines |
  $query[0].data[0].embedding as $q |
  [range($lines | length) | { doc: $lines[.], score: cos($q; $corpus[0].data[.].embedding) }]
  | sort_by(-.score)[:3]
  | .[] | "- \(.doc)"
')"
```

*(For larger corpora, you can persist `corpus.json` once and only re-run `lembed "$query"` at query time, or swap the ranking step for a vector store.)*

### 3. Generate a grounded answer

Pipe the retrieved context into `lmsg` with a system instruction that constrains the model to the retrieved passages, then send to `lchat`:

```bash
printf 'Matching context:\n%s\n' "$top_k" \
  | lmsg -r system "Answer the user's request based ONLY on the retrieved context." \
  | lmsg "User request: $query" \
  | lchat --request \
  | ltext
```

For the full runnable example, see [`examples/14-semantic-rag.sh`](../examples/14-semantic-rag.sh).
