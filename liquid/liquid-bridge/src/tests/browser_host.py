import base64
import hashlib
import json
import pathlib
import socket
import struct
import sys

home = pathlib.Path(sys.argv[1])
listener = socket.create_server(("127.0.0.1", 0))
port = listener.getsockname()[1]
connection = {"url": f"ws://127.0.0.1:{port}", "token": "test"}
(home / "connection.json").write_text(json.dumps(connection))
print("ready", flush=True)
stream = listener.accept()[0].makefile("rwb")

key = ""
while (line := stream.readline().strip()):
    name, _, value = line.decode().partition(":")
    if name.lower() == "sec-websocket-key":
        key = value.strip()
digest = hashlib.sha1((key + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11").encode()).digest()
stream.write(
    b"HTTP/1.1 101 Switching Protocols\r\nupgrade: websocket\r\nconnection: Upgrade\r\n"
    b"sec-websocket-accept: " + base64.b64encode(digest) + b"\r\n\r\n"
)
stream.flush()


def received():
    head = stream.read(2)
    if len(head) < 2 or head[0] != 0x81:
        sys.exit()
    size = head[1] & 127
    if size > 125:
        wide = size == 127
        size = struct.unpack(">Q" if wide else ">H", stream.read(8 if wide else 2))[0]
    mask = stream.read(4)
    return bytes(byte ^ mask[at % 4] for at, byte in enumerate(stream.read(size)))


def send(request_id, **fields):
    reply = json.dumps({"id": request_id, **fields}).encode()
    stream.write(bytes([0x81, 126]) + struct.pack(">H", len(reply)) + reply)
    stream.flush()


tabs = None
comments = {}
audiences = {"internal": True, "public": False}
while True:
    request = json.loads(received())
    if "cancel" in request:
        if request["cancel"] == tabs:
            tabs = None
        continue
    if "browser_tabs" in request.get("stream", {}):
        tabs = request["id"]
        send(tabs, ok=[])
        continue
    call = request["call"]
    answer = [] if call.get("project", {}).get("call") == "threads" else None
    host = call.get("host")
    if isinstance(host, dict) and (query := host.get("automation_transfer_status")):
        if query["thread"] == "moved":
            answer = {
                "job-1": "pending",
                "job-2": "succeeded",
                "job-3": "failed",
                "job-4": "unconfirmed",
            }.get(query["job"])
    git = call.get("git", {}).get("call", {})
    if "comment_on_issue" in git:
        posted = git["comment_on_issue"]
        audience = posted.get("audience") if isinstance(posted, dict) else None
        if not isinstance(audience, str) or audience not in audiences:
            send(request["id"], error="Expected an internal or public issue comment.")
            continue
        notes = comments.setdefault(posted["reference"]["key"], [])
        notes.append(dict(
            id=str(len(notes)), author="ana", at="2026-01-01T00:00:00Z", body=posted["body"],
            internal=audiences[audience], reactions=[],
        ))
    if page := git.get("issue_comments"):
        notes = comments[page["reference"]["key"]]
        index, more = {"recent": (1, "older"), "older": (0, None)}[page["cursor"]]
        answer = [[notes[index]], more]
    if pulls := git.get("pull_request_sizes"):
        sizes = {("o/r", 7): dict(added=4, removed=2), ("o/r", 8): dict(added=0, removed=0)}
        answer = [sizes.get((p["repository"], p["number"])) for p in pulls]
    call = call.get("liquid", call).get("thread", {}).get("call", {})
    if opened := call.get("browser_open"):
        answer = dict(
            tab="t1", state="Ready", url=opened["url"], viewport=opened["viewport"],
            can_go_back=False, can_go_forward=False, agent=False, reveal_force=False, hidden=False,
        )
        send(tabs, item=[answer])
    if call.get("browser_close") == "t1":
        send(tabs, item=[])
    if asked := call.get("browser_download"):
        body = base64.b64encode("{tab}/{id}".format(**asked).encode()).decode()
        answer = {"mime_type": "text/plain", "bytes": body}
    if sent := call.get("browser_upload"):
        (home / "uploaded.json").write_text(json.dumps(sent))
    send(request["id"], ok=answer)
