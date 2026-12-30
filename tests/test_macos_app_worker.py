import hashlib
import os
import re
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

APP = Path("liquid/app/build/macos/Build/Products/Debug/Liquid.app")


def run(*cmd, **kwargs):
    return subprocess.run(cmd, text=True, capture_output=True, timeout=60, **kwargs)


def signing(path):
    report = run("/usr/bin/codesign", "-dvvv", path, check=True).stderr
    return re.findall(r"^Authority=.*$|^TeamIdentifier=.*$|flags=\S+", report, re.M)


class AppWorker(unittest.TestCase):
    @unittest.skipUnless(sys.platform == "darwin" and APP.is_dir(), "needs the built macOS app")
    def test_signed_executables(self):
        folder = APP / "Contents/MacOS"
        run("/usr/bin/codesign", "--verify", "--deep", "--strict", APP, check=True)
        for name in ("liquid-app-worker", "liq"):
            helper = folder / name
            run("/usr/bin/codesign", "--verify", "--strict", helper, check=True)
            self.assertEqual(signing(helper), signing(APP))
            self.assertEqual(run("lipo", "-archs", helper, check=True).stdout,
                             run("lipo", "-archs", folder / "Liquid", check=True).stdout)
        for args in ((), ("--confinement", "unconfined-for-tests")):
            worker = run(folder / "liquid-app-worker", *args, input="")
            self.assertEqual(worker.returncode, 2, args)
            self.assertIn("--confinement seatbelt", worker.stderr)
        self.assertIn("liq app draft write", run(folder / "liq", "help", "--agent", check=True).stdout)

    def test_build_uses_requested_target_and_never_ships_stale_helpers(self):
        root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        project = root / "repo/liquid/app"
        project.mkdir(parents=True)
        (root / "out").mkdir()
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
if [ "$bin" = liquid-app-worker ]; then test "$features" = worker; fi
out="${CARGO_TARGET_DIR:-$TARGET_BUILD_DIR/target}/$triple/release"
mkdir -p "$out"
printf %s "$bin" > "$out/$bin"
chmod +x "$out/$bin"
""")
        cargo.chmod(0o755)
        (root / "xcrun").write_text("""#!/bin/sh
if [ "$1" = dsymutil ]; then cp "$2" "$4"; else printf %s stripped >> "$4"; fi
""")
        (root / "xcrun").chmod(0o755)
        env = dict(PATH=f"{root}:{os.environ['PATH']}", PROJECT_DIR=str(project), TARGET_BUILD_DIR=str(root),
                   EXECUTABLE_FOLDER_PATH="out", ARCHS="arm64", CODE_SIGNING_ALLOWED="NO",
                   DWARF_DSYM_FOLDER_PATH=str(root), CONFIGURATION="Release")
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
        for target, ending in (({"CONFIGURATION": "Debug"}, ""), ({}, "stripped"), ({"CARGO_TARGET_DIR": str(root / "custom")}, "stripped")):
            run(*command, env=env | target, check=True)
            for name in ("liquid-app-worker", "liq"):
                self.assertEqual((root / "out" / name).read_text(), name + ending)
                self.assertEqual((root / f"{name}.dSYM").exists(), ending == "stripped")
        cargo.write_text("#!/bin/sh\nexit 0\n")
        self.assertNotEqual(run(*command, env=env | target).returncode, 0)
        self.assertFalse((root / "out/liquid-app-worker").exists())
