import hashlib
import tomllib
import unittest

from test_m1_validation_contract import ROOT, tracked

COPIES = ROOT / "liquid/third-party"
CHANGES = {
    "Cargo.toml": b'\n[lints.rust]\nunused_imports = "allow"\n',
    "src/raw.rs": b"    slab.data.shrink_to(index + values.len());\n",
}
PUBLISHED = "0645f26d2b9b6ee8bcea18924a049e81ce1c2fe84df41b774d6913a301bf3264"


def packages(folder):
    return [package for package in tomllib.loads((folder / "Cargo.lock").read_text())["package"]
            if package["name"] == "hexane"]


class ThirdParty(unittest.TestCase):
    def test_every_build_uses_the_copy_of_hexane(self):
        [published], [built] = packages(COPIES), packages(ROOT)
        manifest = tomllib.loads((COPIES / "hexane/Cargo.toml").read_text())
        self.assertEqual(manifest["package"]["version"], published["version"])
        self.assertEqual((built["version"], built.get("source")), (published["version"], None),
                         "Automerge asks for a hexane that is not the copy, so its change no longer applies: see SECURITY.md, Supply chain")

    def test_the_copy_of_hexane_is_the_published_source_with_its_changes(self):
        folder = COPIES / "hexane"
        digest = hashlib.sha256()
        for path in sorted(tracked(ROOT, "liquid/third-party/hexane")):
            name, content = path.relative_to(folder).as_posix(), path.read_bytes()
            if name in CHANGES:
                self.assertEqual(content.count(CHANGES[name]), 1, name)
                content = content.replace(CHANGES[name], b"")
            if name != "LICENSE":
                digest.update(name.encode() + b"\0" + content + b"\0")
        self.assertEqual(digest.hexdigest(), PUBLISHED)

    def test_the_app_ships_the_license_of_hexane(self):
        shipped = ROOT / "liquid/app/assets/licenses/LICENSE-hexane"
        self.assertEqual(shipped.read_text(), (COPIES / "hexane/LICENSE").read_text())
