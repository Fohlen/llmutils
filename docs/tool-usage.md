# Tool Usage

Tool calling lets a language model request external actions (fetching live data, querying a database, running a local command) instead of guessing from its training weights.

In `llmutils`, tool use is a plain Unix pipeline built from two dedicated utilities:

- **`ltools`** — attaches tool definitions to an Open Responses request, and later appends tool call + result turns.
- **`lcalls`** — extracts requested tool calls from raw `lchat` output (JSON or SSE) as one JSON object per line (JSONL).

Because `lchat` stays stateless, your shell script owns the execution loop: you decide which tools to run, how to sandbox them, and when to stop.

## 1. Define a tool

Tool definitions are JSON files (or arrays of definitions) following the Open Responses function format. For example, [`examples/tools/open_meteo.json`](../examples/tools/open_meteo.json):

```json
{
  "type": "function",
  "name": "get_weather",
  "description": "Fetch current weather for a latitude and longitude.",
  "parameters": {
    "type": "object",
    "properties": {
      "latitude": { "type": "number" },
      "longitude": { "type": "number" }
    },
    "required": ["latitude", "longitude"],
    "additionalProperties": false
  }
}
```

## 2. Attach tools and send the request

Pipe your prompt through `lmsg` and `ltools`, save the request JSON (you will need it for the second turn), and send it with `lchat --request`:

```bash
lmsg "What is the current weather in Berlin (52.52, 13.41)?" \
  | ltools examples/tools/open_meteo.json > req.json

lchat --request < req.json > resp1.raw
```

`lchat` compiles the tool schema automatically for whichever provider you target (`openai-chat`, `openai-responses`, or `anthropic`).

## 3. Extract and execute the tool call

Use `lcalls` to extract any tool calls from `resp1.raw`. If the model answered directly without calling a tool, `lcalls` outputs nothing and you can print `ltext < resp1.raw`:

```bash
call="$(lcalls < resp1.raw | head -n 1)"
if [ -z "$call" ]; then
  ltext < resp1.raw
  exit 0
fi

call_id="$(jq -r '.call_id' <<< "$call")"
name="$(jq -r '.name' <<< "$call")"
args="$(jq -c '.arguments' <<< "$call")"
lat="$(jq -r '.arguments.latitude' <<< "$call")"
lon="$(jq -r '.arguments.longitude' <<< "$call")"

weather="$(curl -sS "https://api.open-meteo.com/v1/forecast?latitude=${lat}&longitude=${lon}&current_weather=true")"
```

## 4. Return the tool result to the model

Append both the assistant's tool call (`--call`) and your tool's output (`--result`) onto the original `req.json`, then call `lchat --request` again for the final answer:

```bash
ltools --call "$call_id" "$name" "$args" --result "$call_id" "$weather" < req.json \
  | lchat --request \
  | ltext
```

For a complete runnable script, see [`examples/10-tool-loop-weather.sh`](../examples/10-tool-loop-weather.sh).
