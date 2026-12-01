import os
import platform
import re
import subprocess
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
        started = run(str(HELPER))
        self.assertEqual(started.returncode, 2)
        self.assertIn("--confinement", started.stderr)

    def test_the_app_ships_liq_beside_the_worker_signed_like_the_app(self):
        self.assertTrue(LIQ.is_file() and os.access(LIQ, os.X_OK), LIQ)
        self.assertEqual(run("/usr/bin/codesign", "--verify", "--strict", str(LIQ)).returncode, 0)
        self.assertEqual(signing(LIQ), signing(APP))
        self.assertEqual(run("/usr/bin/lipo", "-archs", str(LIQ)).stdout,
                         run("/usr/bin/lipo", "-archs", str(APP / "Contents" / "MacOS" / "Liquid")).stdout)
        reference = run(str(LIQ), "help", "--agent")
        self.assertEqual(reference.returncode, 0)
        self.assertIn("liq app draft write", reference.stdout)


if __name__ == "__main__":
    unittest.main()
