% LATTACH(1) | llmutils

# NAME

lattach - attach files, images, or PDFs to an Open Responses request

# SYNOPSIS

**lattach** [*OPTIONS*] *FILE*...

# DESCRIPTION

**lattach** encodes text/code files, images (PNG, JPEG, WebP, GIF), or PDFs and
appends them to an Open Responses JSON request read from stdin (or creates a
new request).

# OPTIONS

**--max-bytes** *N*
:   Maximum allowed size per file in bytes (default: 20971520).

**--pretty-print**
:   Pretty-print the resulting JSON document.

**-h**, **--help**
:   Print help and exit.

**-V**, **--version**
:   Print version and exit.

# EXAMPLES

```sh
lattach invoice.pdf | lmsg "Extract the total." | lchat --request | ltext
```

# SEE ALSO

**lmsg**(1), **lschema**(1), **ltools**(1), **lchat**(1)
