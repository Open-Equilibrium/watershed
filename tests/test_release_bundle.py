import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

BRIDGE = b"\xfe\xed\0_frb_get_rust_content_hash\0"


def check(files):
    with tempfile.TemporaryDirectory() as folder:
        for name, content in files.items():
            path = Path(folder, "Liquid.app", name)
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(content)
        return subprocess.run([sys.executable, "scripts/check_release_bundle.py", f"{folder}/Liquid.app"],
                              text=True, capture_output=True, timeout=60)


class ReleaseBundle(unittest.TestCase):
    def test_a_bundle_ships_the_bridge_without_the_test_entry(self):
        library = "Contents/Frameworks/liquid_bridge.framework/liquid_bridge"
        self.assertEqual(check({library: BRIDGE, "Contents/Info.plist": b""}).returncode, 0)
        for entry in (b"_liquid_test_open\0", b"liquid/liquid-bridge/src/harness/flutter.rs"):
            for name in (library, "Contents/MacOS/other"):
                refused = check({library: BRIDGE, name: BRIDGE + entry})
                self.assertEqual(refused.returncode, 1, (entry, name))
                self.assertIn(name, refused.stderr)

    def test_a_bundle_without_the_bridge_proves_nothing(self):
        for files in ({}, {"Contents/MacOS/Liquid": b"no bridge"}):
            self.assertIn("holds no Liquid bridge library", check(files).stderr)
