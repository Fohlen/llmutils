% LEMBED(1) | llmutils

# NAME

lembed - generate vector embeddings via an OpenAI or Gemini embeddings endpoint

# SYNOPSIS

**lembed** [*OPTIONS*] [*TEXT*...]

# DESCRIPTION

**lembed** sends text from stdin and/or positional arguments to an
OpenAI-compatible **/embeddings** endpoint and writes the raw JSON response to
stdout.

# OPTIONS

**-K**, **--flags** *FILE*
:   Load flags from a flags file (env: **LLMUTILS_FLAGS**).

**-p**, **--provider** *openai|gemini*
:   Provider protocol (default: **openai**, env: **LEMBED_PROVIDER**, **LLMUTILS_PROVIDER**).

**-m**, **--model** *MODEL*
:   Embedding model ID (env: **LEMBED_MODEL**, **LLMUTILS_MODEL**).

**--base-url** *URL*
:   API base URL (env: **LLMUTILS_BASE_URL**, **OPENAI_BASE_URL**, **GEMINI_BASE_URL**).

**--api-key-env** *VAR*, **--api-key-file** *PATH*
:   Read API key from the named env var or file (env: **LLMUTILS_API_KEY_FILE**).

**--dimensions** *N*
:   Optional output vector dimensions.

**--encoding-format** *float|base64*
:   Optional vector encoding format.

**--lines**
:   Split stdin lines into a batch input array.

**--timeout** *SECS*, **--retries** *N*
:   Request timeout (default: 60) and max retries (default: 3).

**--allow-insecure-http**, **--dry-run**, **-v**/**--verbose**, **-h**/**--help**, **-V**/**--version**
:   Transport diagnostics and standard flags.

# EXAMPLES

```sh
lembed -m text-embedding-3-small "Hello world" | jq '.data[0].embedding | length'
lembed --lines < docs.txt > corpus.json
```

# SEE ALSO

**lchat**(1), **ldecide**(1)
