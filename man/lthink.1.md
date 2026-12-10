% LTHINK(1) | llmutils

# NAME

lthink - extract reasoning/thinking traces from raw LLM JSON or SSE output

# SYNOPSIS

**lthink** [*OPTIONS*]

# DESCRIPTION

**lthink** reads raw LLM response output (JSON or SSE) from stdin (OpenAI Chat,
OpenAI Responses, Anthropic, or Gemini) and streams reasoning or thinking traces to
stdout.

# OPTIONS

**-n**, **--no-newline**
:   Do not append a trailing newline.

**-h**, **--help**
:   Print help and exit.

**-V**, **--version**
:   Print version and exit.

# EXAMPLES

```sh
lchat -m gemini-4-neon --reasoning-effort medium "Solve this" | tee raw.out | ltext
lthink < raw.out
```

# SEE ALSO

**lchat**(1), **ltext**(1), **lmeta**(1), **lcalls**(1)
