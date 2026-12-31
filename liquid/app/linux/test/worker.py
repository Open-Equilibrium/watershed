import json
import subprocess
import sys
from pathlib import Path

worker = Path(sys.argv[1]) / "liquid-app-worker"
if worker.is_symlink():
    sys.exit("The App worker must be inside the bundle.")
for mode, status in [("unconfined-for-tests", 2), ("seatbelt", 1)]:
    refused = subprocess.run([worker, "--confinement", mode], input=b"", capture_output=True, timeout=10)
    if refused.returncode != status:
        sys.exit(f"The Linux worker did not refuse {mode}.")

request = json.dumps({"op": "load", "entry": "app.ts", "files": {
    "app.ts": "import {app} from 'liquid:app'; export default app({queries:{},actions:{}});"
}}).encode()
reply = subprocess.run([worker, "--confinement", "seccomp"], input=len(request).to_bytes(4, "big") + request,
                       stdout=subprocess.PIPE, timeout=10, check=True).stdout
if int.from_bytes(reply[:4], "big") != len(reply) - 4 or json.loads(reply[4:])["status"] != "loaded":
    sys.exit("The confined worker did not load the App.")
