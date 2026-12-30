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


while True:
    request = json.loads(received())
    call = request["call"]
    answer = [] if call.get("project", {}).get("call") == "threads" else None
    call = call.get("liquid", call).get("thread", {}).get("call", {})
    if asked := call.get("browser_download"):
        body = base64.b64encode("{tab}/{id}".format(**asked).encode()).decode()
        answer = {"mime_type": "text/plain", "bytes": body}
    if sent := call.get("browser_upload"):
        (home / "uploaded.json").write_text(json.dumps(sent))
    reply = json.dumps({"id": request["id"], "ok": answer}).encode()
    stream.write(bytes([0x81, 126]) + struct.pack(">H", len(reply)) + reply)
    stream.flush()
