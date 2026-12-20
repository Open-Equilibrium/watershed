import os
import platform
import re
import subprocess
import tempfile
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
APP = ROOT / "liquid" / "app" / "build" / "macos" / "Build" / "Products" / "Debug" / "Liquid.app"
HELPER = APP / "Contents" / "MacOS" / "liquid-app-worker"
LIQ = APP / "Contents" / "MacOS" / "liq"


def run(*command, **options):
    return subprocess.run(command, capture_output=True, text=True, timeout=60, **options)


def signing(path):
    text = run("/usr/bin/codesign", "-dvvv", str(path)).stderr
    flags = re.search(r"^CodeDirectory .* (flags=\S+)", text, re.MULTILINE)
    return (
        re.findall(r"^Authority=.*$", text, re.MULTILINE),
        re.findall(r"^TeamIdentifier=.*$", text, re.MULTILINE),
        flags.group(1) if flags else None,
    )


@unittest.skipUnless(
    platform.system() == "Darwin" and APP.is_dir(),
    "the Liquid macOS app is not built (flutter build macos --debug)",
)
class AppWorkerHelper(unittest.TestCase):
    def test_the_app_ships_the_worker_as_a_helper_signed_like_the_app(self):
        self.assertTrue(HELPER.is_file() and os.access(HELPER, os.X_OK), HELPER)
        self.assertEqual(run("/usr/bin/codesign", "--verify", "--deep", "--strict", str(APP)).returncode, 0)
        self.assertEqual(run("/usr/bin/codesign", "--verify", "--strict", str(HELPER)).returncode, 0)
        self.assertEqual(signing(HELPER), signing(APP))
        self.assertEqual(run("/usr/bin/lipo", "-archs", str(HELPER)).stdout,
                         run("/usr/bin/lipo", "-archs", str(APP / "Contents" / "MacOS" / "Liquid")).stdout)
        for args in ((), ("--confinement", "unconfined-for-tests")):
            started = run(str(HELPER), *args, input="")
            self.assertEqual(started.returncode, 2, args)
            self.assertIn("--confinement seatbelt", started.stderr)

    def test_the_app_ships_liq_beside_the_worker_signed_like_the_app(self):
        self.assertTrue(LIQ.is_file() and os.access(LIQ, os.X_OK), LIQ)
        self.assertEqual(run("/usr/bin/codesign", "--verify", "--strict", str(LIQ)).returncode, 0)
        self.assertEqual(signing(LIQ), signing(APP))
        self.assertEqual(run("/usr/bin/lipo", "-archs", str(LIQ)).stdout,
                         run("/usr/bin/lipo", "-archs", str(APP / "Contents" / "MacOS" / "Liquid")).stdout)
        reference = run(str(LIQ), "help", "--agent")
        self.assertEqual(reference.returncode, 0)
        self.assertIn("liq app draft write", reference.stdout)


FAKE_CARGO = """#!/bin/sh
set -eu
triple=""
binary=""
features=""
while [ $# -gt 0 ]; do
    case "$1" in
        --target) triple=$2; shift ;;
        --bin) binary=$2; shift ;;
        --features) features=$2; shift ;;
    esac
    shift
done
if [ "$binary" = liquid-app-worker ] && [ "$features" != worker ]; then
    echo "error: target \`liquid-app-worker\` requires the features: worker" >&2
    exit 101
fi
if [ -z "${FAKE_CARGO_SKIP:-}" ]; then
    out="${CARGO_TARGET_DIR:-$FAKE_DEFAULT_TARGET}/$triple/release"
    mkdir -p "$out"
    printf 'built %s\n' "$binary" > "$out/$binary"
    chmod +x "$out/$binary"
fi
"""


class AppWorkerBuildScript(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.project = self.root / "repo" / "liquid" / "app"
        self.project.mkdir(parents=True)
        self.bin = self.root / "bin"
        self.bin.mkdir()
        (self.bin / "cargo").write_text(FAKE_CARGO)
        (self.bin / "cargo").chmod(0o755)
        self.products = self.root / "Debug" / "Liquid.app" / "Contents" / "MacOS"
        self.products.mkdir(parents=True)
        self.env = {
            **os.environ,
            "PATH": f"{self.bin}{os.pathsep}{os.environ['PATH']}",
            "PROJECT_DIR": str(self.project),
            "TARGET_BUILD_DIR": str(self.root / "Debug"),
            "EXECUTABLE_FOLDER_PATH": "Liquid.app/Contents/MacOS",
            "ARCHS": "arm64",
            "CODE_SIGNING_ALLOWED": "NO",
            "FAKE_DEFAULT_TARGET": str(self.root / "target"),
        }
        self.env.pop("CARGO_TARGET_DIR", None)
        self.env.pop("FAKE_CARGO_SKIP", None)

    def build(self, **changes):
        env = {**self.env, **changes}
        return subprocess.run(
            ["sh", str(ROOT / "scripts" / "build-macos-app-worker.sh")],
            env=env, capture_output=True, text=True, timeout=60,
        )

    def test_the_helper_and_liq_ship_from_the_cargo_target_dir_that_is_set(self):
        custom = self.root / "custom"
        started = self.build(CARGO_TARGET_DIR=str(custom))

        self.assertEqual(started.returncode, 0, started.stderr)
        self.assertEqual((self.products / "liquid-app-worker").read_text(), "built liquid-app-worker\n")
        self.assertEqual((self.products / "liq").read_text(), "built liq\n")

    def test_without_a_cargo_target_dir_the_repository_target_is_used(self):
        started = self.build()

        self.assertEqual(started.returncode, 0, started.stderr)
        self.assertEqual((self.products / "liquid-app-worker").read_text(), "built liquid-app-worker\n")

    def test_the_worker_is_built_with_its_worker_feature_as_cargo_requires(self):
        started = self.build()

        self.assertEqual(started.returncode, 0, started.stderr)
        self.assertEqual((self.products / "liquid-app-worker").read_text(), "built liquid-app-worker\n")

    def test_a_helper_cargo_does_not_produce_fails_instead_of_shipping_an_earlier_one(self):
        custom = self.root / "custom" / "aarch64-apple-darwin" / "release"
        custom.mkdir(parents=True)
        (custom / "liquid-app-worker").write_text("stale\n")
        (custom / "liquid-app-worker").chmod(0o755)

        started = self.build(CARGO_TARGET_DIR=str(self.root / "custom"), FAKE_CARGO_SKIP="1")

        self.assertNotEqual(started.returncode, 0)
        self.assertFalse((self.products / "liquid-app-worker").exists())


if __name__ == "__main__":
    unittest.main()
