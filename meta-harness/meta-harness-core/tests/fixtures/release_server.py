import json
import ssl
import subprocess
import sys
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

ROOT = Path(sys.argv[1])
CONFIG = """[req]
distinguished_name = name
x509_extensions = extensions
prompt = no
[name]
CN = releases
[extensions]
subjectAltName = IP:127.0.0.1
basicConstraints = critical,CA:FALSE
"""


class Releases(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def redirect(self, address):
        self.send_response(302)
        self.send_header("Location", address)
        self.end_headers()

    def do_GET(self):
        place, _, name = self.path.rpartition("/")
        if place == "/latest/download":
            version = (ROOT / "latest").read_text()
            return self.redirect(f"/download/v{version}/{name}")
        if place.startswith("/download/"):
            elsewhere = ROOT / f"{self.path[1:]}.elsewhere"
            return self.redirect(elsewhere.read_text() if elsewhere.exists() else f"/assets{self.path}")
        file = ROOT / self.path.removeprefix("/assets/")
        if not file.is_file():
            return self.send_error(404)
        content = file.read_bytes()
        self.send_response(200)
        self.send_header("Content-Length", str(len(content)))
        self.end_headers()
        if file.with_name(f"{name}.stalls").exists():
            self.wfile.write(content[: len(content) // 2])
            self.wfile.flush()
            threading.Event().wait()
        self.wfile.write(content)


certificate, key, config = (ROOT / name for name in ("certificate", "key", "config"))
config.write_text(CONFIG)
subprocess.run(["openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "2", "-config", config,
                "-keyout", key, "-out", certificate], check=True, capture_output=True)
context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
context.load_cert_chain(certificate, key)
server = ThreadingHTTPServer(("127.0.0.1", 0), Releases)
server.daemon_threads = True
server.socket = context.wrap_socket(server.socket, server_side=True)
print(json.dumps({"address": f"https://127.0.0.1:{server.server_port}", "certificate": certificate.read_text()}),
      flush=True)
threading.Thread(target=server.serve_forever, daemon=True).start()
sys.stdin.read()
