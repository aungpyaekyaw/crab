#!/usr/bin/env python3
"""Deterministic Claude CLI stand-in: stream-json events, a permission request, interrupt, and EOF."""
import json
import os
import sys

args = sys.argv[1:]
# A "signed-out" file in the project directory simulates a CLI without credentials.
if args[:2] == ["auth", "status"]:
    signed_in = not os.path.exists("signed-out")
    print(json.dumps({"loggedIn": signed_in, "authMethod": "claude.ai" if signed_in else "none",
                      "apiProvider": "firstParty", "email": "dev@example.test" if signed_in else None}))
    sys.exit(0 if signed_in else 1)
if args[:2] == ["auth", "login"]:
    assert "CLAUDE_CODE_USE_BEDROCK" not in os.environ
    os.remove("signed-out")
    print("Opening browser to sign in…\nLogin successful.")
    sys.exit(0)
assert args[:1] == ["-p"], args
assert "CLAUDE_CODE_USE_BEDROCK" not in os.environ
for flag, value in [("--input-format", "stream-json"), ("--output-format", "stream-json"),
                    ("--permission-prompt-tool", "stdio")]:
    assert args[args.index(flag) + 1] == value, args
mode = args[args.index("--permission-mode") + 1]
SESSION = "session-1"


def emit(value):
    print(json.dumps(value), flush=True)


def respond(request_id, response):
    emit({"type": "control_response", "response": {"subtype": "success", "request_id": request_id, "response": response}})


def result(subtype="success", text="Done."):
    emit({"type": "result", "subtype": subtype, "is_error": subtype != "success", "result": text,
          "session_id": SESSION, "total_cost_usd": 0.01})


for line in sys.stdin:
    message = json.loads(line)
    kind = message.get("type")
    if kind == "control_request":
        request = message["request"]
        subtype = request["subtype"]
        if subtype == "initialize":
            # A conversation event may arrive before the response it accompanies.
            emit({"type": "system", "subtype": "init", "session_id": SESSION, "permissionMode": mode})
            respond(message["request_id"], {
                "models": [{"value": "default", "displayName": "Default"},
                           {"value": "test-model", "displayName": "Test model"}],
                "account": {"email": "dev@example.test"},
            })
        elif subtype == "set_permission_mode":
            mode = request["mode"]
            respond(message["request_id"], {})
        elif subtype == "interrupt":
            respond(message["request_id"], {})
            result("error_during_execution", "")
        elif subtype == "exit":
            sys.exit(0)
        else:
            emit({"type": "control_response", "response": {"subtype": "error", "request_id": message["request_id"],
                                                           "error": "unsupported"}})
    elif kind == "user":
        text = message["message"]["content"][0]["text"]
        if text == "exit":
            sys.exit(0)
        emit({"type": "stream_event", "parent_tool_use_id": None,
              "event": {"type": "message_start", "message": {"id": "msg-1"}}})
        for chunk in ["Check", "ing…"]:
            emit({"type": "stream_event", "parent_tool_use_id": None, "event": {
                "type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": chunk}}})
        emit({"type": "assistant", "parent_tool_use_id": None, "session_id": SESSION, "message": {
            "id": "msg-1", "content": [{"type": "text", "text": "Checking…"}]}})
        emit({"type": "assistant", "parent_tool_use_id": None, "session_id": SESSION, "message": {
            "id": "msg-1", "content": [{"type": "tool_use", "id": "tool-1", "name": "Bash",
                                        "input": {"command": "echo test", "description": "Print test"}}]}})
        emit({"type": "control_request", "request_id": "permission-1", "request": {
            "subtype": "can_use_tool", "tool_name": "Bash", "tool_use_id": "tool-1",
            "input": {"command": "echo test", "description": "Print test"}}})
    elif kind == "control_response":
        response = message["response"]
        assert response["request_id"] == "permission-1", response
        assert response["response"]["behavior"] == "deny", response
        emit({"type": "user", "parent_tool_use_id": None, "message": {"role": "user", "content": [
            {"type": "tool_result", "tool_use_id": "tool-1", "is_error": True, "content": "Permission denied"}]}})
        emit({"type": "assistant", "parent_tool_use_id": None, "session_id": SESSION, "message": {
            "id": "msg-2", "content": [{"type": "text", "text": "Command denied (" + mode + ")."}]}})
        result()
