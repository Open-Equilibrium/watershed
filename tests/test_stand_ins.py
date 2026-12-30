import re
import tomllib
import unittest

from test_m1_validation_contract import ROOT, tracked

USERS = {"flterm": "0.0.6", "flutter_math_fork": "0.7.4"}
LOCKED = re.compile(r'^  (\w+):\n    dependency: (.+)\n(?:    .*\n|      .*\n)*?    version: "(.+)"$', re.M)


class StandIns(unittest.TestCase):
    def test_a_stand_in_package_is_looked_at_again_when_a_package_that_uses_it_moves(self):
        locked = {name: (kind, version) for name, kind, version in
                  LOCKED.findall((ROOT / "liquid/app/pubspec.lock").read_text())}
        self.assertEqual({name: locked[name][1] for name in USERS}, USERS,
                         "Read what the new version asks of liquid/app/stand-ins, then change the version here: see SECURITY.md, Supply chain")
        ours = {path.parent.name for path in tracked(ROOT, "liquid/app/stand-ins")
                if path.name == "pubspec.yaml"}
        self.assertEqual({name for name, (kind, _) in locked.items() if "overridden" in kind}, ours)

    def test_automerge_is_built_with_our_hexane_until_one_of_them_moves(self):
        locked = [package for package in tomllib.loads((ROOT / "Cargo.lock").read_text())["package"]
                  if package["name"] in ("automerge", "hexane")]
        published = "registry+https://github.com/rust-lang/crates.io-index"
        self.assertEqual([(package["name"], package["version"], package.get("source")) for package in locked],
                         [("automerge", "0.13.0", published), ("hexane", "1.0.0-alpha.6", published),
                          ("hexane", "1.0.0-alpha.6.1", None)],
                         "Read whether liquid/hexane is still needed and still used, then change the versions here: see SECURITY.md, Supply chain")
        self.assertIn("hexane 1.0.0-alpha.6.1", locked[0]["dependencies"])
