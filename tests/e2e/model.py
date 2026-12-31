"""A stand-in for the model behind an agent CLI.

It speaks the four protocols the CLIs use (Anthropic Messages, OpenAI Responses, OpenAI Chat
Completions, Gemini) and answers from a script. The script gets every string of the request and
returns either something to say or a shell command to run.
"""

import gzip
import json
import subprocess
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

# Names under which the CLIs offer their shell.
SHELLS = ("Bash", "bash", "shell", "exec_command", "shell_command", "local_shell", "run_shell_command",
          "run_command", "run_terminal_command", "run_terminal_cmd", "execute_bash", "execute_command",
          "terminal", "developer__shell", "exec")


def strings(value):
    if isinstance(value, str):
        yield value
    elif isinstance(value, dict):
        for item in value.values():
            yield from strings(item)
    elif isinstance(value, list):
        for item in value:
            yield from strings(item)


def tools_of(protocol, body):
    """[(name, JSON schema of the arguments)] that the request offers."""
    tools = []
    for tool in body.get("tools") or []:
        if protocol == "gemini":
            tools += [(f.get("name"), f.get("parameters") or f.get("parametersJsonSchema"))
                      for f in tool.get("functionDeclarations", [])]
        elif protocol == "chat":
            function = tool.get("function", {})
            tools.append((function.get("name"), function.get("parameters")))
        elif protocol == "messages":
            tools.append((tool.get("name"), tool.get("input_schema")))
        elif tool.get("type") == "namespace":
            tools += [(t.get("name"), t.get("parameters")) for t in tool.get("tools", [])]
        else:
            tools.append((tool.get("name") or tool.get("type"), tool.get("parameters")))
    return tools


def shell_call(tools, command, folder):
    """(tool name, arguments) that run `command`, in whatever shape the CLI declares."""
    offered = dict(tools)
    name = next((n for n in SHELLS if n in offered), None)
    if name is None:
        raise LookupError(f"no shell tool among {sorted(offered)}")
    schema = offered[name] or {}
    properties = schema.get("properties", {})
    key = next((k for k in properties if k.lower() in ("command", "cmd", "commandline", "commands")), "command")
    kind = str(properties.get(key, {}).get("type", "")).lower()
    arguments = {key: (["bash", "-lc", command] if key == "command" else [command]) if kind == "array" else command}
    # Some CLIs refuse a call that lacks an argument they require.
    for other in schema.get("required", []):
        if other in arguments:
            continue
        spec = properties.get(other, {})
        kind = str(spec.get("type", "string")).lower()
        if spec.get("enum"):
            arguments[other] = spec["enum"][0]
        elif "cwd" in other.lower() or "dir" in other.lower():
            arguments[other] = str(folder)
        else:
            arguments[other] = {"boolean": False, "integer": 10000, "number": 10000, "array": [],
                                "object": {}}.get(kind, "run the command")
    return name, arguments


def anthropic(say, call, model, number):
    message = {"id": f"msg_{number}", "type": "message", "role": "assistant", "model": model, "content": [],
               "stop_reason": None, "stop_sequence": None, "usage": {"input_tokens": 1, "output_tokens": 1}}
    stop = "tool_use" if call else "end_turn"
    blocks = []
    if say is not None:
        blocks.append(({"type": "text", "text": ""}, {"type": "text_delta", "text": say}))
    if call:
        blocks.append(({"type": "tool_use", "id": f"toolu_{number}", "name": call[0], "input": {}},
                       {"type": "input_json_delta", "partial_json": json.dumps(call[1])}))
    events = [("message_start", {"message": message})]
    for index, (block, delta) in enumerate(blocks):
        events += [("content_block_start", {"index": index, "content_block": block}),
                   ("content_block_delta", {"index": index, "delta": delta}),
                   ("content_block_stop", {"index": index})]
    events += [("message_delta", {"delta": {"stop_reason": stop, "stop_sequence": None},
                                  "usage": {"output_tokens": 1}}),
               ("message_stop", {})]
    whole = dict(message, stop_reason=stop, content=[{"type": "text", "text": say}] if say is not None else [])
    if call:
        whole["content"].append({"type": "tool_use", "id": f"toolu_{number}", "name": call[0], "input": call[1]})
    return whole, [(name, {"type": name, **data}) for name, data in events]


def responses(say, call, model, number):
    items = []
    if say is not None:
        items.append({"type": "message", "id": f"msg_{number}", "role": "assistant", "status": "completed",
                      "content": [{"type": "output_text", "text": say, "annotations": []}]})
    if call:
        items.append({"type": "function_call", "id": f"fc_{number}", "call_id": f"call_{number}",
                      "name": call[0], "arguments": json.dumps(call[1]), "status": "completed"})
    whole = {"id": f"resp_{number}", "object": "response", "status": "completed", "model": model, "output": items,
             "usage": {"input_tokens": 1, "output_tokens": 1, "total_tokens": 2,
                       "input_tokens_details": {"cached_tokens": 0},
                       "output_tokens_details": {"reasoning_tokens": 0}}}
    events = [("response.created", {"response": dict(whole, status="in_progress", output=[])})]
    for index, item in enumerate(items):
        at = {"item_id": item["id"], "output_index": index}
        if item["type"] == "message":
            part = item["content"][0]
            events += [("response.output_item.added", {"output_index": index, "item": dict(item, content=[])}),
                       ("response.content_part.added", dict(at, content_index=0, part=dict(part, text=""))),
                       ("response.output_text.delta", dict(at, content_index=0, delta=part["text"])),
                       ("response.output_text.done", dict(at, content_index=0, text=part["text"])),
                       ("response.content_part.done", dict(at, content_index=0, part=part))]
        else:
            events += [("response.output_item.added", {"output_index": index, "item": dict(item, arguments="")}),
                       ("response.function_call_arguments.delta", dict(at, delta=item["arguments"])),
                       ("response.function_call_arguments.done", dict(at, arguments=item["arguments"]))]
        events.append(("response.output_item.done", {"output_index": index, "item": item}))
    events.append(("response.completed", {"response": whole}))
    return whole, [(name, {"type": name, "sequence_number": i, **data}) for i, (name, data) in enumerate(events)]


def chat(say, call, model, number, usage):
    base = {"id": f"chatcmpl-{number}", "created": 1700000000, "model": model}
    calls = [{"index": 0, "id": f"call_{number}", "type": "function",
              "function": {"name": call[0], "arguments": json.dumps(call[1])}}] if call else []
    finish = "tool_calls" if call else "stop"
    message = {"role": "assistant", "content": say}
    if calls:
        message["tool_calls"] = calls
    tokens = {"prompt_tokens": 1, "completion_tokens": 1, "total_tokens": 2}
    whole = dict(base, object="chat.completion", usage=tokens,
                 choices=[{"index": 0, "message": message, "finish_reason": finish}])

    def chunk(delta, finish_reason=None):
        return None, dict(base, object="chat.completion.chunk",
                          choices=[{"index": 0, "delta": delta, "finish_reason": finish_reason}])

    events = [chunk({"role": "assistant", "content": ""})]
    if say is not None:
        events.append(chunk({"content": say}))
    if calls:
        events.append(chunk({"tool_calls": calls}))
    events.append(chunk({}, finish))
    if usage:
        events.append((None, dict(base, object="chat.completion.chunk", choices=[], usage=tokens)))
    return whole, events


def gemini(say, call, number):
    parts = [{"text": say}] if say is not None else []
    if call:
        parts.append({"functionCall": {"name": call[0], "args": call[1], "id": f"call_{number}"}})
    whole = {"candidates": [{"content": {"role": "model", "parts": parts}, "finishReason": "STOP", "index": 0}],
             "usageMetadata": {"promptTokenCount": 1, "candidatesTokenCount": 1, "totalTokenCount": 2},
             "modelVersion": "fake", "responseId": f"r{number}"}
    return whole, [(None, whole)]


def serve(decide, folder):
    """Starts the server. `decide(text)` returns ("say", text) or ("run", command).

    Returns the URL and the list that collects the text of every request that offered tools.
    """
    seen = []
    number = [0]

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def send_json(self, value):
            data = json.dumps(value).encode()
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)

        def do_GET(self):
            models = [{"id": "fake-model", "object": "model", "name": "models/fake-model",
                       "supportedGenerationMethods": ["generateContent", "streamGenerateContent"]}]
            self.send_json({"object": "list", "data": models, "models": models})

        def do_HEAD(self):
            self.send_response(200)
            self.end_headers()

        def do_POST(self):
            raw = self.rfile.read(int(self.headers.get("Content-Length", 0)))
            encoding = self.headers.get("Content-Encoding")
            if encoding == "zstd":
                raw = subprocess.run(["zstd", "-d"], input=raw, capture_output=True, check=True).stdout
            elif encoding == "gzip":
                raw = gzip.decompress(raw)
            try:
                body = json.loads(raw or b"{}")
            except ValueError:
                return self.send_json({})
            path = self.path.split("?")[0]
            if "count_tokens" in path or path.endswith(":countTokens"):
                return self.send_json({"input_tokens": 1, "totalTokens": 1})
            if path.endswith((":generateContent", ":streamGenerateContent")):
                protocol = "gemini"
            elif path.endswith("/messages"):
                protocol = "messages"
            elif path.endswith("/responses"):
                protocol = "responses"
            elif path.endswith("/chat/completions"):
                protocol = "chat"
            else:
                return self.send_json({})

            number[0] += 1
            model = body.get("model", "fake-model")
            tools = tools_of(protocol, body)
            say, call = "ok", None  # side requests, such as titles, offer no tools
            if tools:
                text = "\n".join(strings(body))
                seen.append(text)
                action, value = decide(text)
                names = [name for name, _ in tools]
                if action == "run":
                    try:
                        say, call = None, shell_call(tools, value, folder)
                    except LookupError as problem:
                        print(problem, flush=True)
                        say = "No shell."
                elif "submit" in names:  # Junie ends a turn with a tool call
                    say, call = None, ("submit", {"solution_summary": value, "summary": value})
                else:
                    say = value

            stream = body.get("stream") or path.endswith(":streamGenerateContent")
            if protocol == "messages":
                whole, events = anthropic(say, call, model, number[0])
            elif protocol == "responses":
                whole, events = responses(say, call, model, number[0])
            elif protocol == "chat":
                whole, events = chat(say, call, model, number[0],
                                     (body.get("stream_options") or {}).get("include_usage"))
            else:
                whole, events = gemini(say, call, number[0])
            if not stream:
                return self.send_json(whole)
            self.send_response(200)
            self.send_header("Content-Type", "text/event-stream")
            self.send_header("Connection", "close")
            self.end_headers()
            for name, data in events:
                head = f"event: {name}\n" if name else ""
                self.wfile.write(f"{head}data: {json.dumps(data)}\n\n".encode())
            if protocol == "chat":
                self.wfile.write(b"data: [DONE]\n\n")
            self.wfile.flush()

    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return f"http://127.0.0.1:{server.server_address[1]}", seen
