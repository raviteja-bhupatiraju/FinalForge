#!/usr/bin/env python3
"""A stand-in for an OpenAI-compatible server, for the AI shots: it answers with fixed text.

  mock-ai.py PORT

* GET  /v1/models                 the model list;
* POST /v1/chat/completions       with tools (the assistant's chat): the answer depends on the last user message:
                                  "Explain ..." a short explanation; "Make greet shout" an edit_file call, then (after
                                  the tool's result) a closing sentence;
                                  without tools (an inline completion): the text to put at the caret.
"""
import json
import sys
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

EXPLAIN = (
    "- **`greet`** builds the greeting with `format!`.\n"
    "- **`main`** walks the `names` array and prints one line per name.\n\n"
    "The `println!` call is not finished yet: it needs the value for `{}`, for example `greet(n)`."
)
EDIT = {
    "path": "src/main.rs",
    "old_text": '    format!("Hello, {name}!")',
    "new_text": '    let loud = name.to_uppercase();\n    format!("HELLO, {loud}!")',
}
DONE = "I changed `greet` to shout the name; the change waits for your review."
INLINE = "greet(n));"


def chunk(delta, finish=None):
    return {"id": "mock-1", "object": "chat.completion.chunk", "model": "mock-model", "choices": [{"index": 0, "delta": delta, "finish_reason": finish}]}


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *a):
        pass

    def send_json(self, obj):
        body = json.dumps(obj).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        if self.path.endswith("/models"):
            self.send_json({"object": "list", "data": [{"id": "mock-model", "object": "model"}]})
        else:
            self.send_json({})

    def do_POST(self):
        n = int(self.headers.get("Content-Length", "0"))
        req = json.loads(self.rfile.read(n) or b"{}")
        msgs = req.get("messages", [])
        last = msgs[-1] if msgs else {}
        stream = bool(req.get("stream"))
        if not req.get("tools"):
            text, calls = INLINE, None
        elif last.get("role") == "tool":
            text, calls = DONE, None
        else:
            users = [m for m in msgs if m.get("role") == "user"]
            ask = users[-1].get("content", "") if users else ""
            if isinstance(ask, list):
                ask = " ".join(p.get("text", "") for p in ask if isinstance(p, dict))
            if "shout" in ask:
                text, calls = "", [{"id": "call_1", "type": "function", "function": {"name": "edit_file", "arguments": json.dumps(EDIT)}}]
            else:
                text, calls = EXPLAIN, None
        if not stream:
            msg = {"role": "assistant", "content": text or None}
            if calls:
                msg["tool_calls"] = calls
            self.send_json({"id": "mock-1", "object": "chat.completion", "model": "mock-model", "choices": [{"index": 0, "message": msg, "finish_reason": "tool_calls" if calls else "stop"}], "usage": {"prompt_tokens": 10, "completion_tokens": 10, "total_tokens": 20}})
            return
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Cache-Control", "no-cache")
        self.send_header("Connection", "close")
        self.end_headers()
        out = [chunk({"role": "assistant", "content": ""})]
        if text:
            words = text.split(" ")
            for i, w in enumerate(words):
                out.append(chunk({"content": w + (" " if i + 1 < len(words) else "")}))
        if calls:
            for i, c in enumerate(calls):
                out.append(chunk({"tool_calls": [{"index": i, "id": c["id"], "type": "function", "function": c["function"]}]}))
        out.append(chunk({}, "tool_calls" if calls else "stop"))
        for o in out:
            self.wfile.write(("data: " + json.dumps(o) + "\n\n").encode())
        self.wfile.write(b"data: [DONE]\n\n")
        self.wfile.flush()
        self.close_connection = True


if __name__ == "__main__":
    ThreadingHTTPServer(("127.0.0.1", int(sys.argv[1])), Handler).serve_forever()
