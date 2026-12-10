% LTEXT(1) | llmutils

# NAME

ltext - extract assistant text from raw LLM JSON or SSE output

# SYNOPSIS

**ltext** [*OPTIONS*]

# DESCRIPTION

**ltext** reads raw LLM response output (JSON or SSE) from stdin (OpenAI Chat,
OpenAI Responses, Anthropic, or Gemini) and streams the assistant text to stdout.

# OPTIONS

**-n**, **--no-newline**
:   Do not append a trailing newline.

**-h**, **--help**
:   Print help and exit.

**-V**, **--version**
:   Print version and exit.

# EXAMPLES

```sh
lchat -m gpt-4o "Hello" | ltext
```

# SEE ALSO

**lchat**(1), **lthink**(1), **lmeta**(1), **lcalls**(1)
