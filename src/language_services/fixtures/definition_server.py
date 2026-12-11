#!/usr/bin/env python3
"""Deterministic LSP peer for definition navigation integration tests."""
import json
from pathlib import Path
import sys
import time


def send(message):
    data = json.dumps(message).encode()
    sys.stdout.buffer.write(f"Content-Length: {len(data)}\r\n\r\n".encode() + data)
    sys.stdout.buffer.flush()


documents = {}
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
        assert params["capabilities"]["textDocument"]["definition"]["linkSupport"]
        result = {"capabilities": {"definitionProvider": True}}
    elif method == "textDocument/didOpen":
        documents[params["textDocument"]["uri"]] = params["textDocument"]
    elif method == "textDocument/didChange":
        documents[params["textDocument"]["uri"]]["text"] = params["contentChanges"][0]["text"]
    elif method == "textDocument/definition":
        config = json.loads(Path("definition.json").read_text())
        Path("requested.json").write_text(json.dumps(dict(
            params, document=documents[params["textDocument"]["uri"]])))
        time.sleep(config.get("delay", 0))
        if "error" in config:
            send({"jsonrpc": "2.0", "id": message["id"], "error": {
                "code": -32603, "message": config["error"]}})
            continue
        result = config["result"]
    if "id" in message:
        send({"jsonrpc": "2.0", "id": message["id"], "result": result})
