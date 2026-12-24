import json
import os
import socket
import subprocess
import sys
import tempfile

t3, home, version = sys.argv[1:]
ours, theirs = socket.socketpair()
update = {"id": "u1", "fromVersion": "0.0.1", "targetVersion": version, "status": "pending",
          "dbPath": home + "/userdata/statev2.sqlite"}
env = {**os.environ, "T3CODE_HOME": home, "T3CODE_TELEMETRY_ENABLED": "false", "T3CODE_OTEL_SDK_DISABLED": "true",
       "NODE_CHANNEL_FD": str(theirs.fileno()), "NODE_CHANNEL_SERIALIZATION_MODE": "json",
       "T3_SERVICE_LAUNCHER_CONTEXT": json.dumps({"protocol": 4, "childVersion": version, "update": update})}
with socket.create_server(("127.0.0.1", 0)) as free:
    port = str(free.getsockname()[1])
log = tempfile.TemporaryFile()
process = subprocess.Popen(
    [t3, "serve", "--host", "127.0.0.1", "--port", port, "--no-browser", "--base-dir", home],
    cwd=home, env=env, pass_fds=[theirs.fileno()], stdin=subprocess.DEVNULL, stdout=log,
    stderr=subprocess.STDOUT)
theirs.close()
try:
    for line in ours.makefile():
        if json.loads(line)["type"] == "prepared":
            print("prepared", flush=True)
            break
    else:
        code = process.wait()
        log.seek(0)
        print(f"T3 ended with exit code {code} before it was prepared:\n{log.read().decode(errors='replace')}", end="")
        sys.exit(1)
    if sys.stdin.readline():
        ours.sendall(json.dumps({"type": "committed", "updateId": "u1"}).encode() + b"\n")
        sys.stdin.read()
finally:
    agents = subprocess.run(["pgrep", "-P", str(process.pid)], capture_output=True, text=True).stdout.split()
    process.kill()
    process.wait()
    if agents:
        subprocess.run(["kill", "-KILL", *agents], stderr=subprocess.DEVNULL)
