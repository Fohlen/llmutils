lmodels(1)

# NAME

lmodels - list available models from an OpenAI or Anthropic /models endpoint

# SYNOPSIS

*lmodels* [_OPTIONS_]

# DESCRIPTION

*lmodels* queries an OpenAI- or Anthropic-compatible */models* endpoint and
prints one model ID per line to stdout. With *--raw*, it writes the raw JSON
response untouched so it can be piped into *lflags*(1) or *jq*(1).

# OPTIONS

*-K*, *--flags* _FILE_
	Load flags from a curl-style flags file.

*-p*, *--provider* _openai|anthropic_
	Provider protocol (default: *openai*).

*--base-url* _URL_
	Override the API base URL.

*--api-key-env* _VAR_
	Read the API key from the named environment variable.

*--api-key-file* _PATH_
	Read the API key from a file.

*--raw*
	Print the raw */models* JSON response untouched.

*--timeout* _SECS_
	Request timeout in seconds (default: 30).

*--retries* _N_
	Maximum retries on transient HTTP errors (default: 3).

*--allow-insecure-http*
	Allow *http://* for non-localhost base URLs.

*--dry-run*
	Print the sanitized HTTP request to stderr and exit.

*-v*, *--verbose*
	Log retry diagnostics to stderr.

*-h*, *--help*
	Print help and exit.

*-V*, *--version*
	Print version and exit.

# ENVIRONMENT

*LLMUTILS_FLAGS*
	Default flags file when *-K* is not passed.

*LLMUTILS_PROVIDER*
	Default provider (*openai* or *anthropic*).

*LLMUTILS_BASE_URL*, *OPENAI_BASE_URL*, *ANTHROPIC_BASE_URL*
	API base URL fallback chain.

*OPENAI_API_KEY*, *ANTHROPIC_API_KEY*, *LLMUTILS_API_KEY_FILE*
	API key lookup.

*LLMUTILS_TIMEOUT*, *LLMUTILS_RETRIES*
	Default timeout and retry count.

# EXIT STATUS

*0*
	Success.

*1*
	Runtime, network, or response parsing error.

*2*
	Invalid CLI usage or configuration.

# EXAMPLES

List available models:

```
lmodels
```

Inspect capabilities and generate a flags profile:

```
lmodels --raw | lflags -p openai-chat gpt-4o > gpt-4o.flags
```

# SEE ALSO

*lflags*(1), *lchat*(1)
