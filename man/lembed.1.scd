lembed(1)

# NAME

lembed - generate vector embeddings via an OpenAI-compatible /embeddings endpoint

# SYNOPSIS

*lembed* [_OPTIONS_] [_TEXT_...]

# DESCRIPTION

*lembed* sends text from stdin and/or positional arguments to an
OpenAI-compatible */embeddings* endpoint and writes the raw JSON response to
stdout.

# OPTIONS

*-K*, *--flags* _FILE_
	Load flags from a flags file (env: *LLMUTILS_FLAGS*).

*-m*, *--model* _MODEL_
	Embedding model ID (env: *LEMBED_MODEL*, *LLMUTILS_MODEL*).

*--base-url* _URL_
	API base URL (env: *LLMUTILS_BASE_URL*, *OPENAI_BASE_URL*).

*--api-key-env* _VAR_, *--api-key-file* _PATH_
	Read API key from the named env var or file (env: *LLMUTILS_API_KEY_FILE*).

*--dimensions* _N_
	Optional output vector dimensions.

*--encoding-format* _float|base64_
	Optional vector encoding format.

*--lines*
	Split stdin lines into a batch input array.

*--timeout* _SECS_, *--retries* _N_
	Request timeout (default: 60) and max retries (default: 3).

*--allow-insecure-http*, *--dry-run*, *-v*/*--verbose*, *-h*/*--help*, *-V*/*--version*
	Transport diagnostics and standard flags.

# EXAMPLES

```
lembed -m text-embedding-3-small "Hello world" | jq '.data[0].embedding | length'
lembed --lines < docs.txt > corpus.json
```

# SEE ALSO

*lchat*(1), *ldecide*(1)
