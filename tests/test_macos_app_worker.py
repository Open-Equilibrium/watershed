import hashlib
import os
import platform
import re
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

APP = Path("liquid/app/build/macos/Build/Products/Debug/Liquid.app")
MODEL_HOST = Path("liquid/liquid-model-runtime/src/host.rs")
SHIPPED = {"liquid-app-worker": "MacOS", "liquid-model-worker": "Helpers", "liq": "MacOS"}


def run(*cmd, **kwargs):
    return subprocess.run(cmd, text=True, capture_output=True, timeout=60, **kwargs)


def signing(path):
    report = run("/usr/bin/codesign", "-dvvv", path, check=True).stderr
    return re.findall(r"^Authority=.*$|^TeamIdentifier=.*$|flags=\S+", report, re.M)


class AppWorker(unittest.TestCase):
    @unittest.skipUnless(sys.platform == "darwin" and APP.is_dir(), "needs the built macOS app")
    def test_signed_executables(self):
        contents = APP.resolve() / "Contents"
        run("/usr/bin/codesign", "--verify", "--deep", "--strict", APP, check=True)
        for name, folder in SHIPPED.items():
            helper = contents / folder / name
            run("/usr/bin/codesign", "--verify", "--strict", helper, check=True)
            self.assertEqual(signing(helper), signing(APP))
            self.assertEqual(run("lipo", "-archs", helper, check=True).stdout,
                             run("lipo", "-archs", contents / "MacOS/Liquid", check=True).stdout)
        for name in ("liquid-app-worker", "liquid-model-worker"):
            for args in ((), ("--confinement", "unconfined-for-tests")):
                worker = run(contents / SHIPPED[name] / name, *args, input="")
                self.assertEqual(worker.returncode, 2, args)
                self.assertIn("--confinement seatbelt", worker.stderr)
        self.assertIn("liq app draft write", run(contents / "MacOS/liq", "help", "--agent", check=True).stdout)

    @unittest.skipUnless(platform.machine() == "arm64" and APP.is_dir(), "needs the built app for Apple silicon")
    def test_the_shipped_model_worker_reaches_its_answer_under_its_real_profile(self):
        worker = APP.resolve() / "Contents/Helpers/liquid-model-worker"
        profile = re.search(r'SEATBELT_PROFILE: &str = r#"(.*?)"#', MODEL_HOST.read_text(), re.S)[1]
        with open(MODEL_HOST, "rb") as no_model:
            ended = subprocess.run(["/usr/bin/sandbox-exec", "-p", profile, "-D", f"WORKER={worker}",
                                    "-D", f"FOLDER={worker.parent}", worker, "--confinement", "seatbelt"],
                                   stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=no_model, env={}, timeout=60)
        self.assertEqual(ended.returncode, 0)
        self.assertRegex(ended.stdout[4:].decode(), "no_graphics|the model file could not be loaded")

    def test_build_uses_requested_target_and_never_ships_stale_helpers(self):
        root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        project = root / "repo/liquid/app"
        project.mkdir(parents=True)
        (root / "out/MacOS").mkdir(parents=True)
        files = {"../../../viewers.lock": "lock\n", "../../../../scripts/install-viewers.mjs": "install\n",
                 "engine/docx.pack": "engine", "fonts/a.zst": "font"}
        office = root / "liquid/app/assets/office"
        office.mkdir(parents=True)
        for path, text in files.items():
            name = os.path.relpath(os.path.normpath(office / path), root)
            (root / name).parent.mkdir(parents=True, exist_ok=True)
            (root / name).write_text(text)
        installed = office / "engine/installed.txt"

        def inventory(older=None):
            return "".join(f"{hashlib.sha256((text + 'older' * (path == older)).encode()).hexdigest()}  {path}\n"
                           for path, text in files.items())
        cargo = root / "cargo"
        cargo.write_text("""#!/bin/sh
set -eu
while [ $# -gt 0 ]; do
  case "$1" in --bin) bin=$2;; --target) triple=$2;; --features) features=$2;; esac
  shift
done
if [ "$bin" != liq ]; then test "$features" = worker; fi
out="${CARGO_TARGET_DIR:-$TARGET_BUILD_DIR/target}/$triple/release"
mkdir -p "$out"
printf %s "$bin" > "$out/$bin"
chmod +x "$out/$bin"
""")
        cargo.chmod(0o755)
        env = dict(PATH=f"{root}:{os.environ['PATH']}", PROJECT_DIR=str(project), TARGET_BUILD_DIR=str(root),
                   EXECUTABLE_FOLDER_PATH="out/MacOS", CONTENTS_FOLDER_PATH="out", ARCHS="arm64", CODE_SIGNING_ALLOWED="NO")
        command = ["sh", "scripts/build-macos-app-worker.sh"]
        hashless = root / "hashless"
        hashless.mkdir()
        (hashless / "shasum").write_text("#!/bin/sh\nexit 127\n")
        (hashless / "shasum").chmod(0o755)
        refusals = [(None, env), ("", env), *((inventory(older), env) for older in files),
                    (inventory(), env | {"PATH": f"{hashless}:{env['PATH']}"})]
        for stale, using in refusals:
            if stale is not None:
                installed.write_text(stale)
            refused = run(*command, env=using)
            self.assertNotEqual(refused.returncode, 0)
            self.assertIn("run node scripts/install-viewers.mjs", refused.stderr)
        installed.write_text(inventory())
        engine = root / "liquid/liquid-model-runtime/engine"
        engine.mkdir(parents=True)
        (engine / "libllama.a").write_text("library")
        for sum in (None, "older", "library"):
            if sum:
                (engine / "built.txt").write_text(f"{hashlib.sha256(sum.encode()).hexdigest()}  libllama.a\n")
            built = run(*command, env=env)
            if sum != "library":
                self.assertNotEqual(built.returncode, 0)
                self.assertIn("run node scripts/build-llama.mjs", built.stderr)
        for target in ({}, {"CARGO_TARGET_DIR": str(root / "custom")}):
            run(*command, env=env | target, check=True)
            for name, folder in SHIPPED.items():
                self.assertEqual((root / "out" / folder / name).read_text(), name)
        cargo.write_text("#!/bin/sh\nexit 0\n")
        self.assertNotEqual(run(*command, env=env | target).returncode, 0)
        self.assertFalse((root / "out/MacOS/liquid-app-worker").exists())
