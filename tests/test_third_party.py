import hashlib
import tomllib
import unittest

from test_m1_validation_contract import ROOT, tracked

COPIES = ROOT / "liquid/third-party"
ADDED = {"LICENSE", "src/arena.rs"}
SPLICE = b"        slab.data.splice(index, local_del, values);\n"
CHANGES = {
    "Cargo.toml": [(b'\n[lints.rust]\nunused_imports = "allow"\n', b"", 1)],
    "src/lib.rs": [(b"mod arena;\n", b"", 1)],
    "src/raw.rs": [
        (b"use crate::arena::Arena;\n", b"", 1),
        (b"    data: Arena,\n", b"    data: Vec<u8>,\n", 1),
        (b"data: Vec::new().into() }", b"data: Vec::new() }", 1),
        (b"data: data.to_vec().into(),\n", b"data: data.to_vec(),\n", 1),
        (SPLICE, b"        splice_bytes(&mut slab.data, index, local_del, values);\n", 2),
        (b"        right.into()\n", b"        right\n", 1),
        (b"    slab.data.shrink_to(index + values.len());\n", b"", 1),
    ],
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
            for ours, theirs, times in CHANGES.get(name, []):
                self.assertEqual(content.count(ours), times, (name, ours))
                content = content.replace(ours, theirs)
            if name not in ADDED:
                digest.update(name.encode() + b"\0" + content + b"\0")
        self.assertEqual(digest.hexdigest(), PUBLISHED)

    def test_the_app_ships_the_license_of_hexane(self):
        shipped = ROOT / "liquid/app/assets/licenses/LICENSE-hexane"
        self.assertEqual(shipped.read_text(), (COPIES / "hexane/LICENSE").read_text())
