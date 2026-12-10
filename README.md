llmutils
--------

`llmutils` are the basic [discovery](#discovery--configuration), [building](#creating-messages), [transport](#transport) and [filtering](#filtering) utilities for large language models.

Using `llmutils` is easy, fast, composable and allows you to separate storage of your artefacts (prompts, schemas, documents etc.) from the execution of an LLM.

Below is [example 1](./examples/01-commit-msg.sh) which takes a repository's `git diff` and turns it into commit message:

```bash
git diff --staged \
| lmsg -r system "Write a single-line Conventional Commit message (<= 72 chars). Output only the message." \
| lchat --request -m gemini-4-neon \
| ltext
```

`llmutils` allows to compose a range of capabilities by using standard linux pipes ([example 8](./examples/08-pdf-invoice.sh)):

```bash
lattach "$pdf" \
| lmsg "Extract the vendor, invoice number, line items, and total from this PDF invoice." \
| lschema "$dir/schemas/invoice.schema.json" \
| lchat --request -m gemini-4-neon \
| ltext \
| jq .
```

## Installation

### Pre-built binaries (macOS & Linux)

Download the tarball for your platform from [GitHub Releases](https://github.com/Fohlen/llmutils/releases) (includes compiled binaries and man pages):

```bash
# Example: macOS Apple Silicon (see Releases for Linux x86_64/arm64 and macOS x86_64)
curl -sSL https://github.com/Fohlen/llmutils/releases/latest/download/llmutils-v0.7.0-aarch64-apple-darwin.tar.gz | tar -xz
sudo cp llmutils-*/bin/* /usr/local/bin/
sudo cp llmutils-*/share/man/man1/* /usr/local/share/man/man1/
```

### Homebrew (macOS / Linux)

```bash
brew install --formula https://raw.githubusercontent.com/Fohlen/llmutils/main/Formula/llmutils.rb
```

### Cargo

```bash
cargo install --git https://github.com/Fohlen/llmutils
```

### From source (with man pages)

Requires Rust and `pandoc` (for man pages):

```bash
git clone https://github.com/Fohlen/llmutils.git
cd llmutils
make install            # builds tiny plumbing bins (--no-default-features) + HTTP bins + man pages
```

To build only the 9 zero-HTTP/zero-TLS plumbing utilities (`ltext`, `lthink`, `lmeta`, `lcalls`, `lmsg`, `lattach`, `lschema`, `ltools`, `lflags`):

```bash
cargo build --release --no-default-features --bins
```

### Debian / Ubuntu (`.deb`)

```bash
cargo install cargo-deb
make build man
cargo deb --no-build
sudo dpkg -i target/debian/llmutils_*.deb
```

## Discovery & Configuration

Since messages in `llmutils` are agnostic regardless of the chosen model or provider, one can obtain a list of the current-of-the day models available from your  endpoint of choice (e.g OpenRouter) using:

```bash
export OPENAI_BASE_URL=https://openrouter.ai/api/v1/
export OPENAI_API_KEY=xyz
lmodels
```

We can then use the model names to learn more about their capabilities:

```bash
export LLMUTILS_MODEL=gpt-4
lflags > gpt-4.flags
# e.g thinking effort, etc, model specific

lchat -K gpt-4.flags  # apply flags to transfer
```

`llmutils` currently supports several widespread wire formats which we hope cover the majority of providers:
- [OpenAI Chat & Responses](https://github.com/openai/openai-openapi/blob/master/openapi.yaml)
- [Antrophic](https://github.com/laszukdawid/anthropic-openapi-spec)
- [OpenResponses](https://www.openresponses.org)
- [TypeSafe JEV](https://docs.typesafe.ai/introduction)
- [Gemini API](https://aistudio.google.com/api-reference)

## Creating messages

Although it is possible to send raw messages to chat models, e.g using `echo "Hello World" | lchat` this is not where `llmutils` shines, its strength is composing multi-part messages. 

We begin with an example [JSON schema](https://json-schema.org) used for [structured model outputs](https://developers.openai.com/api/docs/guides/structured-outputs):
```yaml
$schema: https://json-schema.org/draft/2020-12/schema
title: riddle_answer
type: object
properties:
  answer:
    type: string
    description: Concise final answer to the riddle.
  steps:
    type: array
    items:
      type: string
    description: Ordered physical steps to solve it.
  confidence:
    type: string
    enum:
      - low
      - medium
      - high
required:
  - answer
  - steps
  - confidence
additionalProperties: false
```

We can use `lschema` to create the appropriate message in the [OpenResponses](https://www.openresponses.org) format:

```bash
lschema examples/schemas/riddle_answer.schema.json
```

Further we can attach any file we would like with `lattach`:

```bash
lattach examples/prompts/riddle.txt
```

We can add additional messages to our prompt as well:
```bash
lmsg "You are an expert riddle solver, solve my riddle!"
```

We can permute this in any way we like, e.g `lmsg | lattach | lschema` which builds a conversation with ordered message history.

## Transport

The most important aspect of inference is inference! Using the previously built request, we can fire away at our model with `lchat`:

```bash
lmsg "Please solve the riddle" \
| lattach examples/prompts/riddle.txt \
| lschema examples/schemas/riddle_answer.schema.json \
| lchat --request
```

This will return the raw response from your chat model with your specified configuration (temperature etc.), `--retries` and `--timeout`.

Likewise there are `ldecide` (for [Decisions](https://developers.openai.com/api/docs/guides/decisions)) and `lembed` (for [Vector embeddings](https://developers.openai.com/api/docs/guides/embeddings)), which function identically but call their respective endpoints.

## Filtering

Language models are complex systems and their responses expose more than mere text. You may wish to filter the resulting response to a more digestable format. `ltext`, `lthink` and `lmeta` are your friends:

```bash
# ask the model to solve a riddle
lattach examples/prompts/riddle.txt \
| lchat --request > reasoning_response

# read the raw text
ltext < reasoning_response

# read the thinking traces
lthink < reasoning_response

# read associated metadata
lmeta < reasoning_response
```

## Advanced Topics

- [Tool Usage](./docs/tool-usage.md) — define tools with `ltools`, extract calls with `lcalls`, and wire up a shell tool-execution loop.
- [Retrieval-Augmented Generation (RAG)](./docs/rag-flow.md) — embed a corpus with `lembed`, retrieve top-k matches, and ground `lchat` answers in external context.
