#!/usr/bin/env python3
import json
import os
import sys
import uuid
from pathlib import Path

arguments = sys.argv[1:]
home = Path(os.environ["CLAUDE_CONFIG_DIR"])
login = os.environ.get("CLAUDE_SECURESTORAGE_CONFIG_DIR")
credentials = Path(login or home) / ".credentials.json"

if "--version" in arguments:
    print("2.1.329 (Claude Code)")
    sys.exit(0)
if arguments[:2] == ["auth", "status"]:
    signed_in = credentials.exists()
    print(json.dumps({"loggedIn": signed_in, "authMethod": "claude.ai"}))
    sys.exit(0 if signed_in else 1)
if arguments[:2] == ["auth", "logout"]:
    credentials.unlink(missing_ok=True)
    sys.exit(0)
if "stream-json" not in arguments:
    sys.exit(1)


def option(name):
    values = [a.split("=", 1)[1] for a in arguments if a.startswith(f"{name}=")]
    return values[0] if values else None


resumed = option("--resume")
session = resumed or option("--session-id") or str(uuid.uuid4())
transcript = home / "projects" / "repo" / f"{session}.jsonl"
usage = {"input_tokens": 1, "output_tokens": 1}


def say(message):
    message = {"session_id": session, "uuid": str(uuid.uuid4()), **message}
    print(json.dumps(message), flush=True)
    return message


def keep(message):
    transcript.parent.mkdir(parents=True, exist_ok=True)
    with transcript.open("a", encoding="utf-8") as file:
        file.write(json.dumps({"sessionId": session, **message}) + "\n")


def answer(prompt):
    known = resumed is not None and transcript.exists()
    if prompt.startswith("wait for "):
        Path(prompt.removeprefix("wait for ").splitlines()[0]).read_text(encoding="utf-8")
    keep({"type": "user", "uuid": str(uuid.uuid4()), "message": {"role": "user", "content": prompt}})
    say({"type": "system", "subtype": "init", "apiKeySource": "none", "cwd": os.getcwd(),
         "claude_code_version": "2.1.329", "tools": [], "mcp_servers": [], "model": "sonnet",
         "permissionMode": "bypassPermissions", "slash_commands": [], "output_style": "default",
         "skills": [], "plugins": [], "agents": []})
    rules = home / "CLAUDE.md"
    text = json.dumps({"home": str(home), "login": login, "resumed": known,
                       "rules": rules.read_text(encoding="utf-8") if rules.exists() else None})
    keep(say({"type": "assistant", "parent_tool_use_id": None, "message": {
        "id": f"msg_{uuid.uuid4().hex}", "type": "message", "role": "assistant", "model": "sonnet",
        "content": [{"type": "text", "text": text}], "stop_reason": None, "stop_sequence": None,
        "usage": usage}}))
    say({"type": "result", "subtype": "success", "is_error": False, "duration_ms": 1,
         "duration_api_ms": 1, "num_turns": 1, "result": text, "stop_reason": "end_turn",
         "total_cost_usd": 0, "usage": usage, "modelUsage": {}, "permission_denials": []})


for line in sys.stdin:
    message = json.loads(line)
    if message["type"] == "control_request":
        asked = message["request"]
        response = {}
        if asked["subtype"] == "mcp_set_servers":
            response = {"added": list(asked["servers"]), "removed": [], "errors": {}}
        elif asked["subtype"] == "initialize":
            response = {"commands": [], "output_style": "default", "models": [],
                        "available_output_styles": ["default"],
                        "account": {"email": "contract@example.invalid"}}
        print(json.dumps({"type": "control_response", "response": {
            "subtype": "success", "request_id": message["request_id"], "response": response}}),
            flush=True)
    elif message["type"] == "user":
        content = message["message"]["content"]
        answer(content if isinstance(content, str) else content[0].get("text", ""))
