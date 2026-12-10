#!/usr/bin/env python3
"""Deterministic stdio peer: notifications before responses, approval, and EOF."""
import json
import sys


def emit(value):
    print(json.dumps(value), flush=True)


def event(method, **params):
    emit({"method": method, "params": {"threadId": "thread", "turnId": "turn", **params}})


for line in sys.stdin:
    message = json.loads(line)
    assert "jsonrpc" not in message
    method = message.get("method")
    result = {}
    if method == "test/exit":
        sys.exit(0)
    if method == "account/read":
        result = {"account": {"type": "apiKey"}}
    elif method == "model/list":
        result = {"data": [{"model": "test", "displayName": "Test model"}]}
    elif method == "thread/start":
        assert message["params"]["approvalPolicy"] == "on-request"
        assert message["params"]["config"]["model_verbosity"] == "low"
        result = {"thread": {"id": "thread"}}
    elif method == "turn/start":
        event("turn/started", turn={"id": "turn", "status": "inProgress"})
        event("item/started", item={"id": "user", "type": "userMessage", "content": message["params"]["input"]})
        event("item/agentMessage/delta", itemId="reply", delta="Checking…")
        emit({"id": "approval-1", "method": "item/commandExecution/requestApproval", "params": {
            "threadId": "thread", "turnId": "turn", "command": "echo test", "cwd": "/test", "reason": "Test approval"
        }})
        result = {"turn": {"id": "turn", "status": "inProgress"}}
    elif message.get("id") == "approval-1":
        assert message["result"]["decision"] == "decline"
        event("serverRequest/resolved", requestId="approval-1")
        event("item/completed", item={"id": "reply", "type": "agentMessage", "text": "Command denied."})
        event("turn/diff/updated", diff="diff --git a/test.txt b/test.txt\n--- a/test.txt\n+++ b/test.txt\n@@ -1 +1 @@\n-before\n+after\n")
        event("turn/completed", turn={"id": "turn", "status": "completed"})
        continue
    elif method == "turn/interrupt":
        event("turn/completed", turn={"id": "turn", "status": "interrupted"})
    if "id" in message:
        emit({"id": message["id"], "result": result})
