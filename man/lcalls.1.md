% LCALLS(1) | llmutils

# NAME

lcalls - extract tool/function calls as JSONL from raw LLM output

# SYNOPSIS

**lcalls** [*OPTIONS*]

# DESCRIPTION

**lcalls** reads raw LLM response output (JSON or SSE) from stdin and prints each
requested tool call as a JSONL line (**{"call_id","name","arguments"}**).

# OPTIONS

**--pretty-print**
:   Pretty-print each tool call JSON object.

**-h**, **--help**
:   Print help and exit.

**-V**, **--version**
:   Print version and exit.

# EXAMPLES

```sh
lchat --request < req.json | lcalls | jq -r '.name'
```

# SEE ALSO

**ltools**(1), **lchat**(1), **ltext**(1), **lmeta**(1)
