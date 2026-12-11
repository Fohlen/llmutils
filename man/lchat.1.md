% LCHAT(1) | llmutils

# NAME

lchat - send a prompt or Open Responses request to an LLM provider

# SYNOPSIS

**lchat** [*OPTIONS*] [*PROMPT*...]

# DESCRIPTION

**lchat** sends a prompt (from stdin and/or positional arguments) or an Open
Responses JSON request (**--request**) to an OpenAI Chat, OpenAI Responses,
Anthropic Messages, or Google Gemini endpoint and writes the raw response (SSE or JSON) to stdout.

# OPTIONS

**-K**, **--flags** *FILE*
:   Load flags from a flags file (env: **LLMUTILS_FLAGS**).

**-p**, **--provider** *PROTOCOL*
:   **openai-chat**, **openai-responses**, **anthropic**, or **gemini** (env: **LLMUTILS_PROVIDER**).

**-m**, **--model** *MODEL*
:   Model ID (env: **LLMUTILS_MODEL**).

**--base-url** *URL*
:   API base URL (env: **LLMUTILS_BASE_URL**, **OPENAI_BASE_URL**, **ANTHROPIC_BASE_URL**, **GEMINI_BASE_URL**).

**--api-key-env** *VAR*, **--api-key-file** *PATH*
:   Read API key from the named env var or file (env: **LLMUTILS_API_KEY_FILE**).

**--anthropic-version** *VERSION*
:   Override the `anthropic-version` HTTP header (default: `2023-06-01`, env: **ANTHROPIC_VERSION**).

**-s**, **--system** *TEXT*, **--system-file** *PATH*
:   System prompt inline or from a file (env: **LLMUTILS_SYSTEM**).

**-t**, **--temperature** *FLOAT*
:   Sampling temperature.

**--max-tokens** *INT*
:   Maximum output tokens (default: 4096 for Anthropic).

**--reasoning-effort** *low|medium|high*
:   Reasoning effort (maps to **reasoning_effort**, **reasoning.effort**, or Anthropic **thinking** budget).

**--request**
:   Read an Open Responses JSON request from stdin.

**--no-stream**
:   Disable SSE streaming and request a single JSON response.

**--timeout** *SECS*, **--retries** *N*
:   Request timeout (default: 120) and max retries (default: 3).

**--allow-insecure-http**, **--dry-run**, **-v**/**--verbose**, **-h**/**--help**, **-V**/**--version**
:   Transport diagnostics and standard flags.

# EXAMPLES

```sh
lchat -m gpt-4o "Explain pipes in one sentence." | ltext
lmsg "Summarize" | lattach notes.txt | lchat --request -m gpt-4o | ltext
```

# SEE ALSO

**lmsg**(1), **lattach**(1), **lschema**(1), **ltools**(1), **ltext**(1), **lthink**(1), **lmeta**(1), **lcalls**(1)
