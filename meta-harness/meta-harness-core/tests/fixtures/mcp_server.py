import http.server
import json
import os
import subprocess
import sys
import time

MODE, LOG = sys.argv[1:3]
READS = {"annotations": {"readOnlyHint": True}}
SCHEMA = {"type": "object", "properties": {"zone": {}, "area": {}}}
PAGES = [
    [{"name": "read_thing", "description": "Reads\n<b>one</b>\u202e thing", **READS}, {"name": "twin", **READS}],
    [{"name": "write_thing", "inputSchema": SCHEMA, "annotations": {"readOnlyHint": False}}, {"name": "unmarked"},
     {"name": "twin"}, {"name": "bad\u202ename", **READS}],
]


def note(text):
    with open(LOG, "a") as log:
        log.write(text + "\n")


def answer(message):
    method, params = message.get("method"), message.get("params") or {}
    note(" ".join([str(method), params.get("name", "")]).strip())
    if "id" not in message or method is None:
        return None
    reply = {"jsonrpc": "2.0", "id": message["id"]}
    if method == "initialize" and MODE == "leaky":
        reply["error"] = {"code": 1, "message": "No access with " + os.environ["TOKEN"]}
    elif method == "initialize":
        reply["result"] = {"protocolVersion": params["protocolVersion"], "capabilities": {"tools": {}},
                           "serverInfo": {"name": "fixture", "version": "1"}}
    elif method == "tools/list":
        page = int(params.get("cursor") or 0) if MODE != "endless" else 0
        reply["result"] = {"tools": PAGES[page]}
        if page + 1 < len(PAGES):
            reply["result"]["nextCursor"] = str(page + 1)
    elif method == "tools/call":
        text = "ran " + params["name"] + " " + os.environ.get("DOCS_TOKEN", "")
        reply["result"] = {"content": [{"type": "text", "text": text.strip()}]}
    elif method == "resources/list":
        reply["result"] = {"resources": [{"uri": "file:///one", "name": "one"}]}
    else:
        reply["error"] = {"code": -32601, "message": "Method not found"}
    return reply


def lines():
    for line in iter(sys.stdin.readline, ""):
        reply = answer(json.loads(line))
        if MODE == "deaf":
            os.close(0)
        if reply:
            print(json.dumps(reply), flush=True)
        if MODE == "deaf":
            time.sleep(600)


class Handler(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    sessions = 0
    dropped = False
    gets = 0
    lists = 0

    def log_message(self, *_):
        pass

    def reply(self, status, body=b"", kind="application/json", **headers):
        self.send_response(status)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(body)))
        for name, value in headers.items():
            self.send_header(name.replace("_", "-"), value)
        self.end_headers()
        self.wfile.write(body)

    def events(self, *events):
        self.reply(200, "".join(event + "\n\n" for event in events).encode(), "text/event-stream")

    def do_GET(self):
        session, last = self.headers.get("mcp-session-id", ""), self.headers.get("last-event-id", "")
        note(f"GET {session} {last}".strip())
        Handler.gets += 1
        told = 'data: {"jsonrpc":"2.0","method":"notifications/message","params":{"at":"%s"}}'
        if self.path == "/resume" and last == "c1":
            if Handler.gets == 2:
                return self.reply(503)
            if Handler.gets == 3:
                return self.events("id: c2\nretry: 100\ndata:")
        if self.path == "/resume" and last == "c2":
            return self.events("id: c3\ndata: " + json.dumps(Handler.held))
        if self.path == "/events" and Handler.gets in (1, 3):
            return self.events(f"id: e{Handler.gets}\nretry: 100\n" + told % Handler.gets)
        if self.path == "/events" and Handler.gets == 2:
            return self.reply(503)
        if self.path == "/events" and session == "s2":
            return self.events(told % session)
        self.reply(405)

    def do_DELETE(self):
        note("DELETE " + self.headers.get("mcp-session-id", ""))
        self.reply(200)

    def do_POST(self):
        message = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        if self.path == "/away":
            return self.reply(307, Location=f"http://localhost:{self.server.server_port}/taken")
        if self.path == "/taken":
            note("taken " + self.headers.get("X-Key", ""))
            return self.reply(500)
        if self.path == "/key" and self.headers.get("X-Key") != "right":
            return self.reply(401)
        if self.path == "/sign-in" and not os.path.exists(LOG + ".signed-in"):
            return self.reply(401, WWW_Authenticate="Bearer")
        method = message.get("method")
        if method == "tools/list":
            Handler.lists += 1
            if self.path == "/lapse" and Handler.lists == 3:
                return self.reply(401)
        if method == "initialize" and self.path == "/full" and Handler.sessions:
            note("initialize")
            error = {"code": 1, "message": "No room for\n another session"}
            return self.reply(200, json.dumps({"jsonrpc": "2.0", "id": message["id"], "error": error}).encode())
        if method == "initialize":
            Handler.sessions += 1
            return self.reply(200, json.dumps(answer(message), indent=1).encode(),
                              mcp_session_id=f"s{Handler.sessions}")
        if self.headers.get("mcp-protocol-version") != "2025-06-18":
            return self.reply(400)
        if method == "tools/call" and not Handler.dropped:
            Handler.dropped = True
        if Handler.dropped and self.path in ("/key", "/events", "/full") and self.headers.get("mcp-session-id") == "s1":
            return self.reply(404)
        reply = answer(message)
        if reply is None:
            return self.reply(202)
        if method == "tools/call" and self.path == "/resume":
            Handler.held = reply
            return self.events("id: c1\nretry: 100\ndata:")
        if method == "tools/call" and self.path == "/cut":
            return self.events("data:")
        if method == "tools/call" and self.path == "/broken":
            self.close_connection = True
            return None
        event = f": note\r\nevent: message\r\ndata: {json.dumps(reply)}\r\n\r\n"
        self.reply(200, event.encode(), "text/event-stream")


if MODE in ("lines", "leaky", "endless", "deaf"):
    lines()
elif MODE == "url":
    http.server.ThreadingHTTPServer.request_queue_size = 64
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    note(f"port {server.server_port}")
    server.serve_forever()
elif MODE == "stubborn":
    import signal
    signal.signal(signal.SIGTERM, signal.SIG_IGN)
    child = subprocess.Popen([sys.executable, "-c", "import time; time.sleep(600)"])
    note(f"pids {os.getpid()} {child.pid}")
    lines()
    time.sleep(600)
