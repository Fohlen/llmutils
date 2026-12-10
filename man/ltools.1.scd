ltools(1)

# NAME

ltools - attach tool definitions or tool call/result turns to a request

# SYNOPSIS

*ltools* [_OPTIONS_] [_TOOL_FILE_...]

# DESCRIPTION

*ltools* attaches function tool definitions (*tools[]*) from JSON files, or
appends *function_call* and *function_call_output* items to *input[]* on an
Open Responses JSON request.

# OPTIONS

*--call* _ID_ _NAME_ _ARGS_
	Append a *function_call* item to *input[]*.

*--result* _ID_ _OUTPUT_
	Append a *function_call_output* item to *input[]*.

*--pretty-print*
	Pretty-print the resulting JSON document.

*-h*, *--help*
	Print help and exit.

*-V*, *--version*
	Print version and exit.

# EXAMPLES

```
lmsg "Weather in Berlin?" | ltools open_meteo.json > req.json
ltools --call "$id" get_weather "$args" --result "$id" "$out" < req.json | lchat --request | ltext
```

# SEE ALSO

*lcalls*(1), *lmsg*(1), *lchat*(1)
