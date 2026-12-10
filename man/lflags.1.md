% LFLAGS(1) | llmutils

# NAME

lflags - generate a reusable -K/--flags profile for an LLM model

# SYNOPSIS

**lflags** [*OPTIONS*] *MODEL*

# DESCRIPTION

**lflags** generates a curl-style flags file compatible with **-K**/**--flags** and
**LLMUTILS_FLAGS**. When **lmodels --raw** JSON is piped to stdin, **lflags**
validates that *MODEL* exists and includes a capability summary comment
(context length, max output tokens, schema/reasoning/tools support, and input
modalities).

# OPTIONS

**-p**, **--provider** *PROTOCOL*
:   Include **--provider** in the generated flags file.

**--base-url** *URL*
:   Include **--base-url** in the generated flags file.

**-h**, **--help**
:   Print help and exit.

**-V**, **--version**
:   Print version and exit.

# ENVIRONMENT

**LLMUTILS_PROVIDER**
:   Default **--provider** value when **-p** is omitted.

**LLMUTILS_BASE_URL**, **OPENAI_BASE_URL**
:   Default **--base-url** value when **--base-url** is omitted.

# EXIT STATUS

**0**
:   Success.

**1**
:   Runtime error, invalid JSON, or model not found in stdin JSON.

**2**
:   Missing *MODEL* argument or invalid CLI usage.

# EXAMPLES

Generate a flags file directly:

```sh
lflags -p openai-chat gpt-4o > gpt-4o.flags
```

Generate a flags file validated against **/models** metadata:

```sh
lmodels --raw | lflags -p openai-chat gpt-4o > gpt-4o.flags
lchat -K gpt-4o.flags "Hello" | ltext
```

# SEE ALSO

**lmodels**(1), **lchat**(1)
