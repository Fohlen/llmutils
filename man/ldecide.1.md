% LDECIDE(1) | llmutils

# NAME

ldecide - evaluate predicate, choice, or score questions via POST /decisions

# SYNOPSIS

**ldecide** [*OPTIONS*] [*TEXT*...]

# DESCRIPTION

**ldecide** evaluates structured predicate, choice, or score questions against
input text via **POST /decisions** and writes the raw JSON response to stdout.

# OPTIONS

**-K**, **--flags** *FILE*
:   Load flags from a flags file (env: **LLMUTILS_FLAGS**).

**-p**, **--provider** *openai|jev*
:   Decision wire format (default: **openai**, env: **LDECIDE_PROVIDER**).

**-m**, **--model** *MODEL*
:   Decision model ID (env: **LDECIDE_MODEL**).

**--base-url** *URL*
:   API base URL (env: **LLMUTILS_BASE_URL**, **OPENAI_BASE_URL**).

**--api-key-env** *VAR*, **--api-key-file** *PATH*
:   Read API key from the named env var or file (env: **LLMUTILS_API_KEY_FILE**).

**--predicate** *INSTRUCTIONS*
:   Add a predicate / boolean probability question.

**--choice** *A,B,...* *INSTRUCTIONS*
:   Add a multiple-choice question (comma-separated options).

**--score** *L1,L2,...* *INSTRUCTIONS*
:   Add a score question (comma-separated levels).

**--questions** *FILE*
:   Load questions JSON (array for **openai**, object for **jev**).

**--timeout** *SECS*, **--retries** *N*
:   Request timeout (default: 60) and max retries (default: 3).

**--allow-insecure-http**, **--dry-run**, **-v**/**--verbose**, **-h**/**--help**, **-V**/**--version**
:   Transport diagnostics and standard flags.

# EXAMPLES

```sh
echo "Server returned 502" | ldecide --choice "bug,billing,other" "Classify this ticket"
```

# SEE ALSO

**lchat**(1), **lembed**(1)
