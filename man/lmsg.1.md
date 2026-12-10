% LMSG(1) | llmutils

# NAME

lmsg - append a message or system instruction to an Open Responses request

# SYNOPSIS

**lmsg** [*OPTIONS*] [*TEXT*...]

# DESCRIPTION

**lmsg** reads an optional Open Responses JSON request (or plain text) from stdin
and appends a message with the specified role, or sets **instructions** when
**-r system** is used.

# OPTIONS

**-r**, **--role** *ROLE*
:   Message role: **user**, **assistant**, **system**, or **developer** (default: **user**).

**-f**, **--file** *PATH*
:   Read message text from a file instead of positional arguments.

**--pretty-print**
:   Pretty-print the resulting JSON document.

**-h**, **--help**
:   Print help and exit.

**-V**, **--version**
:   Print version and exit.

# EXAMPLES

```sh
git diff --staged | lmsg -r system "Write a concise commit message." | lchat --request | ltext
```

# SEE ALSO

**lattach**(1), **lschema**(1), **ltools**(1), **lchat**(1)
