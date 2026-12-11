"""Deterministic LSP peer for import completion and quick-fix integration tests."""
import json
import sys
import time


def send(message):
    data = json.dumps(message).encode()
    sys.stdout.buffer.write(f"Content-Length: {len(data)}\r\n\r\n".encode() + data)
    sys.stdout.buffer.flush()


text = ""
uri = ""
while True:
    headers = {}
    while line := sys.stdin.buffer.readline():
        if line in (b"\r\n", b"\n"):
            break
        key, value = line.decode().split(":", 1)
        headers[key.lower()] = value.strip()
    if not headers:
        break
    message = json.loads(sys.stdin.buffer.read(int(headers["content-length"])))
    method, params = message["method"], message.get("params", {})
    result = None
    if method == "initialize":
        assert "additionalTextEdits" in params["capabilities"]["textDocument"]["completion"]["completionItem"]["resolveSupport"]["properties"]
        result = {"capabilities": {"completionProvider": {"resolveProvider": True}}}
    elif method == "textDocument/didOpen":
        text, uri = params["textDocument"]["text"], params["textDocument"]["uri"]
    elif method == "textDocument/didChange":
        text = params["contentChanges"][0]["text"]
    elif method == "textDocument/completion":
        position = params["position"]
        start = dict(position, character=position["character"] - 5)
        result = [{"label": "makeTea", "labelDetails": {"description": "./tea"},
                   "data": {"serverToken": 123}, "textEdit": {
                       "range": {"start": start, "end": position}, "newText": "makeTea"}}]
    elif method == "completionItem/resolve":
        assert params["data"] == {"serverToken": 123}, params
        # The completion's original UTF-16 coordinates must round-trip unchanged.
        assert params["textEdit"]["range"]["end"]["character"] == len(text.splitlines()[-1].encode("utf-16-le")) // 2
        time.sleep(0.1)
        result = dict(params, additionalTextEdits=[{
            "range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 0}},
            "newText": 'import { makeTea } from "./tea";\n\n'}])
    elif method == "textDocument/codeAction":
        result = [{"title": 'Add import from "./tea"', "kind": "quickfix",
                   "edit": {"changes": {uri: [{
                       "range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 0}},
                       "newText": 'import { makeTea } from "./tea";\n\n'}]}},
                   "command": {"title": "", "command": "_typescript.applyCodeActionCommand",
                               "arguments": [{"action": {"fixName": "import"}}]}}]
    if "id" in message:
        send({"jsonrpc": "2.0", "id": message["id"], "result": result})
