lschema(1)

# NAME

lschema - attach a JSON Schema to an Open Responses request

# SYNOPSIS

*lschema* [_OPTIONS_] _SCHEMA_FILE_

# DESCRIPTION

*lschema* attaches a JSON Schema under *text.format* on an Open Responses JSON
request (or wraps plain text from stdin) so *lchat*(1) enforces structured JSON
output across providers.

# OPTIONS

*--name* _NAME_
	Override the schema name (default: schema *title* or filename stem).

*--no-strict*
	Set *strict: false* on the *json_schema* format.

*--pretty-print*
	Pretty-print the resulting JSON document.

*-h*, *--help*
	Print help and exit.

*-V*, *--version*
	Print version and exit.

# EXAMPLES

```
lmsg "Solve the riddle" | lschema riddle.schema.json | lchat --request | ltext | jq .
```

# SEE ALSO

*lmsg*(1), *lattach*(1), *ltools*(1), *lchat*(1)
