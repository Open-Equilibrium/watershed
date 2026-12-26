import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

MACH_O = b"\xcf\xfa\xed\xfe"
SYMBOL = b"\0_frb_get_rust_content_hash\0"


def check(files):
    with tempfile.TemporaryDirectory() as folder:
        for name, content in files.items():
            path = Path(folder, "Liquid.app", name)
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(content)
        return subprocess.run([sys.executable, "scripts/check_release_bundle.py", f"{folder}/Liquid.app"],
                              text=True, capture_output=True, timeout=60)


def features(*args):
    lines = subprocess.check_output(["cargo", "tree", "--locked", "-e", "normal", "--prefix", "none", "-f", "{p}|{f}", *args], text=True)
    return {feature.split(" ")[0] for line in lines.splitlines() if line for feature in line.split("|")[1].split(",")}


class ReleaseBundle(unittest.TestCase):
    def test_no_shipped_crate_has_a_feature_for_tests(self):
        only_tests = {"pty", "test-clock", "test-harness", "test-unsynced", "test-util", "unconfined-for-tests"}
        self.assertLessEqual(only_tests, features("--workspace", "--all-features"))
        for shipped in (["liquid_bridge"], ["liquid-cli"], ["meta-harness-cli"], ["meta-harness-launcher"], ["liquid-app-runtime", "--features", "worker"]):
            self.assertEqual(features("-p", *shipped) & only_tests, set(), shipped)

    def test_a_bundle_ships_the_bridge_without_the_test_entry(self):
        library = "Contents/Frameworks/liquid_bridge.framework/liquid_bridge"
        for native in (MACH_O, b"\xca\xfe\xba\xbe", b"\x7fELF", b"MZ\x90\0"):
            self.assertEqual(check({library: native + SYMBOL, "Contents/Info.plist": b""}).returncode, 0)
        for entry in (b"_liquid_test_open\0", b"liquid/liquid-bridge/src/harness/flutter.rs",
                      b"liquid\\liquid-bridge\\src\\harness.rs", b"\0unconfined-for-tests\0"):
            for name in (library, "Contents/MacOS/other"):
                refused = check({library: MACH_O + SYMBOL, name: MACH_O + SYMBOL + entry})
                self.assertEqual(refused.returncode, 1, (entry, name))
                self.assertIn(name, refused.stderr)

    def test_a_bundle_without_the_bridge_proves_nothing(self):
        for files in ({}, {"Contents/MacOS/Liquid": MACH_O}, {"Contents/Resources/names.txt": SYMBOL}):
            refused = check(files)
            self.assertEqual(refused.returncode, 1, files)
            self.assertIn("holds no Liquid bridge library", refused.stderr)
