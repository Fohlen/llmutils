% LMETA(1) | llmutils

# NAME

lmeta - extract normalized response metadata as JSON from raw LLM output

# SYNOPSIS

**lmeta** [*OPTIONS*]

# DESCRIPTION

**lmeta** reads raw LLM response output (JSON or SSE) from stdin and prints a
normalized JSON object containing **id**, **model**, **finish_reason**, and **usage**.

# OPTIONS

**--pretty-print**
:   Pretty-print the JSON output.

**-h**, **--help**
:   Print help and exit.

**-V**, **--version**
:   Print version and exit.

# EXAMPLES

```sh
lchat -m gpt-4o "Hello" | tee raw.out | ltext
lmeta --pretty-print < raw.out
```

# SEE ALSO

**lchat**(1), **ltext**(1), **lthink**(1), **lcalls**(1)
