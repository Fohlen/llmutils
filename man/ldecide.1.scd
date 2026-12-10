ldecide(1)

# NAME

ldecide - evaluate predicate, choice, or score questions via POST /decisions

# SYNOPSIS

*ldecide* [_OPTIONS_] [_TEXT_...]

# DESCRIPTION

*ldecide* evaluates structured predicate, choice, or score questions against
input text via *POST /decisions* and writes the raw JSON response to stdout.

# OPTIONS

*-K*, *--flags* _FILE_
	Load flags from a flags file (env: *LLMUTILS_FLAGS*).

*-p*, *--provider* _openai|jev_
	Decision wire format (default: *openai*, env: *LDECIDE_PROVIDER*).

*-m*, *--model* _MODEL_
	Decision model ID (env: *LDECIDE_MODEL*).

*--base-url* _URL_
	API base URL (env: *LLMUTILS_BASE_URL*, *OPENAI_BASE_URL*).

*--api-key-env* _VAR_, *--api-key-file* _PATH_
	Read API key from the named env var or file (env: *LLMUTILS_API_KEY_FILE*).

*--predicate* _INSTRUCTIONS_
	Add a predicate / boolean probability question.

*--choice* _A,B,..._ _INSTRUCTIONS_
	Add a multiple-choice question (comma-separated options).

*--score* _L1,L2,..._ _INSTRUCTIONS_
	Add a score question (comma-separated levels).

*--questions* _FILE_
	Load questions JSON (array for *openai*, object for *jev*).

*--timeout* _SECS_, *--retries* _N_
	Request timeout (default: 60) and max retries (default: 3).

*--allow-insecure-http*, *--dry-run*, *-v*/*--verbose*, *-h*/*--help*, *-V*/*--version*
	Transport diagnostics and standard flags.

# EXAMPLES

```
echo "Server returned 502" | ldecide --choice "bug,billing,other" "Classify this ticket"
```

# SEE ALSO

*lchat*(1), *lembed*(1)
