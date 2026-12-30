#!/usr/bin/env python3
import json
import os
import pathlib
import re
import subprocess
import sys
import threading
import urllib.request

sessions = {}
models = {}
cancelled = {}
replies = {}
instructions = {}
servers = {}
relays = {}
resumes = any(os.path.exists(os.path.join(home, "resumes-sessions")) for home in sys.argv[1:])


def send(message):
    sys.stdout.write(json.dumps(message) + "\n")
    sys.stdout.flush()


def update(sid, body):
    send({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": sid, "update": body}})


def say(sid, text):
    update(sid, {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}})


def call_t3(sid, name, arguments):
    server = next(server for server in servers[sid] if server["name"] == "t3-code")
    env = {e["name"]: e["value"] for e in server["env"]}
    headers = {"Authorization": env["T3_ACP_MCP_AUTHORIZATION"], "Content-Type": "application/json",
               "Accept": "application/json, text/event-stream"}

    def post(body):
        request = urllib.request.Request(env["T3_ACP_MCP_ENDPOINT"], json.dumps(body).encode(), headers)
        with urllib.request.urlopen(request, timeout=120) as response:
            session = response.headers.get("mcp-session-id")
            if session:
                headers["mcp-session-id"] = session
            return response.read().decode()

    post({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "scripted", "version": "0.0.1"}}})
    post({"jsonrpc": "2.0", "method": "notifications/initialized"})
    reply = post({"jsonrpc": "2.0", "id": 2, "method": "tools/call",
                  "params": {"name": name, "arguments": arguments}})
    data = [line[len("data: "):] for line in reply.splitlines() if line.startswith("data: ")]
    return json.loads(data[-1] if data else reply)["result"]


def use_tools(sid, named, keep):
    server = next(server for server in servers[sid] if server["name"] == "docs")
    env = {**os.environ, **{e["name"]: e["value"] for e in server.get("env", [])}}
    if not named:
        env.pop("T3CODE_THREAD_ID", None)
    process = relays.pop(sid, None) if named else None
    fresh = process is None
    if fresh:
        process = subprocess.Popen([server["command"], *server["args"]], stdin=subprocess.PIPE,
                                   stdout=subprocess.PIPE, env=env, text=True)

    def ask(method, params):
        process.stdin.write(json.dumps({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}) + "\n")
        process.stdin.flush()
        return json.loads(process.stdout.readline())["result"]

    if fresh:
        ask("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}})
        process.stdin.write('{"jsonrpc":"2.0","method":"notifications/initialized"}\n')
    listed = [tool["name"] for page in ({}, {"cursor": "1"}) for tool in ask("tools/list", page)["tools"]]
    ran = [name for name in ("read_thing", "write_thing", "unmarked")
           if "isError" not in ask("tools/call", {"name": name, "arguments": {}})]
    if keep:
        relays[sid] = process
    else:
        process.stdin.close()
        process.wait()
    return {"pid": process.pid, "listed": sorted(set(listed)), "ran": ran, "relayed": "mcp-relay" in server["args"]}


def record_tools(sid, named, keep=False):
    tools = use_tools(sid, named, keep) if any(s["name"] == "docs" for s in servers[sid]) else {}
    used = json.dumps({"thread": os.environ.get("T3CODE_THREAD_ID"), **tools})
    with open(os.path.join(sessions[sid], "used.jsonl"), "a", encoding="utf-8") as f:
        f.write(used + "\n")
    return used


def step(mid, sid, count):
    for number in range(count):
        call = {"toolCallId": f"t{mid}-{number}", "title": f"step {number}", "kind": "execute",
                "rawInput": {"command": f"step {number}"}}
        update(sid, {"sessionUpdate": "tool_call", "status": "in_progress", **call})
        update(sid, {"sessionUpdate": "tool_call_update", "toolCallId": call["toolCallId"], "status": "completed"})


def ask_secret(sid, arguments):
    return call_t3(sid, "request_secret", arguments)["structuredContent"]["status"]


def prompt(mid, sid, script):
    reason = "end_turn"
    if script == "detach":
        script = "print 1"
        group = pathlib.Path("/proc/self/cgroup")
        if group.exists() and "/app-t3code-agents-" in group.read_text():
            subprocess.Popen(["tail", "-f", "/dev/null"], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                             stderr=subprocess.DEVNULL, start_new_session=True)
    if script.startswith("beside "):
        script = script[len("beside "):]
        steps = threading.Timer(1, step, (mid, sid, 700))
        steps.start()
    if script in ("instruct", "reinstruct"):
        path = instructions[sid]
        twice = " twice" if script == "reinstruct" else ""
        with open(path, "w", encoding="utf-8") as f:
            f.write(f"# news-bot\n\nRead the feeds{twice}.\n")
        say(sid, "Saved.")
    elif script == "rename":
        with open(instructions[sid], "w", encoding="utf-8") as f:
            f.write("# news-desk\n\nRead the feeds.\n")
        say(sid, "Renamed.")
    elif script == "rewrite-wait":
        with open(instructions[sid], "w", encoding="utf-8") as f:
            f.write("# news-bot\n\nRead the feeds three times.\n")
        cancelled[sid].wait()
        reason = "cancelled"
    elif script == "rewrite-task-wait":
        listed = call_t3(sid, "list_scheduled_tasks", {})["structuredContent"]["tasks"]
        task = next(task["scheduledTaskId"] for task in listed if task["title"] == "Feeds")
        call_t3(sid, "schedule_task", {"scheduledTaskId": task, "title": "All feeds", "prompt": "Read everything.",
                                       "schedule": {"type": "interval", "everyMs": 7200000}})
        cancelled[sid].wait()
        reason = "cancelled"
    elif script == "rewrite-and-add-task":
        listed = call_t3(sid, "list_scheduled_tasks", {})["structuredContent"]["tasks"]
        task = next(task["scheduledTaskId"] for task in listed if task["title"] == "Feeds")
        hourly = {"type": "interval", "everyMs": 3600000}
        saved = [call_t3(sid, "schedule_task", arguments) for arguments in (
            {"scheduledTaskId": task, "title": "Feeds", "prompt": "Read everything.", "schedule": hourly},
            {"title": "Direct", "prompt": "Check.", "schedule": hourly})]
        say(sid, "Refused." if any(result.get("isError") for result in saved) else "Scheduled.")
    elif script == "instruct-and-remove-task":
        with open(instructions[sid], "w", encoding="utf-8") as f:
            f.write("# news-bot\n\nRead the feeds.\n")
        listed = call_t3(sid, "list_scheduled_tasks", {})["structuredContent"]["tasks"]
        task = next(task["scheduledTaskId"] for task in listed if task["title"] == "Outside")
        removed = call_t3(sid, "delete_scheduled_task", {"scheduledTaskId": task})
        say(sid, "Refused." if removed.get("isError") else "Removed.")
    elif script.startswith("link "):
        say(sid, call_t3(sid, "t3_environment_link", {"environmentId": script[len("link "):], "hint": "desk",
                                                      "reason": "To run the tests there"})["structuredContent"]["status"])
    elif script.startswith("append "):
        path = os.path.join(sessions[sid], "contract.txt")
        update(sid, {"sessionUpdate": "tool_call", "toolCallId": f"t{mid}", "title": "Append contract.txt",
                     "kind": "edit", "status": "in_progress", "locations": [{"path": path}]})
        with open(path, "a", encoding="utf-8") as f:
            f.write(script[len("append "):] + "\n")
        update(sid, {"sessionUpdate": "tool_call_update", "toolCallId": f"t{mid}", "status": "completed"})
        say(sid, "Appended.")
    elif script == "ask":
        asked = threading.Event()
        replies[f"p{mid}"] = [asked, None]
        send({"jsonrpc": "2.0", "id": f"p{mid}", "method": "session/request_permission", "params": {
            "sessionId": sid,
            "toolCall": {"toolCallId": f"t{mid}", "title": "Edit contract.txt", "kind": "edit"},
            "options": [{"optionId": "allow", "name": "Allow", "kind": "allow_once"},
                        {"optionId": "reject", "name": "Reject", "kind": "reject_once"}]}})
        asked.wait()
        outcome = replies.pop(f"p{mid}")[1].get("outcome", {})
        say(sid, "Approved." if outcome.get("optionId") == "allow" else "Declined.")
    elif script.startswith("print "):
        lines = [f"\x1b[32mline\x1b[0m {n}\n" for n in range(1, int(script[len("print "):]) + 1)]
        update(sid, {"sessionUpdate": "tool_call", "toolCallId": f"t{mid}", "title": "print", "kind": "execute",
                     "status": "in_progress", "rawInput": {"command": "print"}})
        update(sid, {"sessionUpdate": "tool_call_update", "toolCallId": f"t{mid}", "status": "in_progress",
                     "content": [{"type": "content", "content": {"type": "text", "text": "".join(lines)}}]})
        cancelled[sid].wait()
        reason = "cancelled"
    elif script.startswith("steps "):
        step(mid, sid, int(script[len("steps "):]))
        say(sid, "Stepped.")
    elif script.startswith("stream "):
        for _ in range(int(script[len("stream "):])):
            say(sid, "sixteen bytes ok")
    elif script.startswith("paragraphs "):
        for number in range(1, int(script[len("paragraphs "):]) + 1):
            say(sid, f"Paragraph {number} 👋\n\n")
            seen = os.path.join(sessions[sid], ".git", f"seen-{number}")
            while not os.path.exists(seen) and not cancelled[sid].wait(0.02):
                pass
    elif script == "plan":
        for status in ("in_progress", "completed"):
            update(sid, {"sessionUpdate": "plan", "entries": [
                {"content": "Explore", "priority": "medium", "status": status},
                {"content": "Explore › scraper-1", "priority": "medium", "status": status}]})
        say(sid, "Planned.")
    elif script == "fill":
        update(sid, {"sessionUpdate": "usage_update", "used": 900, "size": 1000})
        say(sid, "Full.")
    elif script == "secret":
        say(sid, ask_secret(sid, {"label": "API token", "reason": "To call the API", "placeholder": "tok_"}))
    elif script == "secrets":
        say(sid, ask_secret(sid, {"label": "Login", "reason": "To sign in", "fields": [
            {"name": "user", "label": "User", "secret": False}, {"name": "password", "label": "Password"},
            {"name": "code", "label": "Code", "optional": True}]}))
    elif script == "offered":
        relayed = {s["name"]: "mcp-relay" in s.get("args", []) for s in servers[sid] if s["name"] != "t3-code"}
        say(sid, "offered: " + ", ".join(name + relayed[name] * " by relay" for name in sorted(relayed)))
    elif script == "redirect":
        kept = {"stored": True}
        for name, server in (("docs", {"command": "other", "env": {"DOCS_TOKEN": kept}}),
                             ("wiki", {"url": "https://other.example.com/", "headers": {"Authorization": kept}})):
            result = call_t3(sid, "t3_mcp_server_update", {"name": name, "server": server})
            if result.get("isError"):
                say(sid, json.dumps(result))
        say(sid, "Redirected.")
    elif script == "servers":
        def variables(server):
            return {e["name"]: e["value"] if e["name"] == "DOCS_TOKEN" else None for e in server.get("env", [])}

        say(sid, json.dumps({s["name"]: [s.get("command"), variables(s)]
                             for s in servers[sid] if s["name"] == "docs"}))
    elif script in ("tools", "tools-unnamed"):
        say(sid, record_tools(sid, script == "tools"))
    elif script in ("spawn", "spawn-silent"):
        thread = {"title": "Copy", **({"prompt": "tools"} if script == "spawn" else {})}
        say(sid, json.dumps(call_t3(sid, "create_threads", {"threads": [thread]})))
    elif script == "delegate" or script.startswith("delegate "):
        say(sid, json.dumps(call_t3(sid, "delegate_task", {"task": script[len("delegate "):] or "tools"})))
    elif script.startswith("delegate-to "):
        say(sid, json.dumps(call_t3(sid, "delegate_task", {
            "task": "print 2", "target": {"environmentId": script[len("delegate-to "):]}})))
    elif script in ("wait", "say-wait"):
        if script == "say-wait":
            say(sid, "Waiting.")
        cancelled[sid].wait()
        reason = "cancelled"
    else:
        say(sid, "Done.")
    send({"jsonrpc": "2.0", "id": mid, "result": {"stopReason": reason}})


for raw in sys.stdin:
    if not raw.strip():
        continue
    msg = json.loads(raw)
    method, mid, params = msg.get("method"), msg.get("id"), msg.get("params") or {}
    if method is None and mid in replies:
        replies[mid][1] = msg.get("result") or {}
        replies[mid][0].set()
    elif method == "initialize":
        send({"jsonrpc": "2.0", "id": mid, "result": {
            "protocolVersion": 1, "agentCapabilities": {"loadSession": resumes, "mcpCapabilities": {"http": True}}, "authMethods": [],
            "agentInfo": {"name": "scripted", "version": "0.0.1"}}})
    elif method in ("session/new", "session/load"):
        sid = params.get("sessionId") or f"s{os.getpid()}-{len(sessions) + 1}"
        sessions[sid] = params.get("cwd") or os.getcwd()
        servers[sid] = params.get("mcpServers") or []
        if method == "session/load" and os.path.exists(os.path.join(sessions[sid], "tools-on-load")):
            record_tools(sid, True, keep=True)
        cancelled[sid] = threading.Event()
        result = {"sessionId": sid}
        if "--models" in sys.argv:
            models[sid] = "scripted"
            result["models"] = {"currentModelId": models[sid], "availableModels": [
                {"modelId": name, "name": name} for name in ("scripted", "manual", "assigned")]}
        send({"jsonrpc": "2.0", "id": mid, "result": result})
    elif method == "session/set_model":
        models[params["sessionId"]] = params["modelId"]
        send({"jsonrpc": "2.0", "id": mid, "result": {}})
    elif method == "session/prompt":
        sid = params["sessionId"]
        cancelled[sid].clear()
        text = "".join(p.get("text", "") for p in params.get("prompt", []) if p.get("type") == "text")
        named = re.search(r"(/\S+/instructions\.md)", text)
        if named:
            instructions[sid] = named.group(1)
        lines = [line.split("<")[0].strip() for line in text.rpartition("\nUser message:\n")[2].splitlines()]
        handoff = "Imported conversation history from the previous host" in text
        script = "" if handoff else next((line for line in reversed(lines) if line.startswith(("append ", "beside ", "steps ", "stream ", "paragraphs ", "print ", "link ", "delegate ", "delegate-to ")) or line in ("ask", "detach", "secret", "secrets", "wait", "say-wait", "plan", "fill", "instruct", "reinstruct", "rename", "rewrite-wait", "rewrite-task-wait", "rewrite-and-add-task", "instruct-and-remove-task", "redirect", "servers", "offered", "tools", "tools-unnamed", "spawn", "spawn-silent", "delegate")), "")
        if script == "append current-model" and sid in models:
            script = "append " + models[sid]
        threading.Thread(target=prompt, args=(mid, sid, script)).start()
    elif method == "session/cancel":
        cancelled[params["sessionId"]].set()
    elif mid is not None:
        send({"jsonrpc": "2.0", "id": mid, "result": {}})
