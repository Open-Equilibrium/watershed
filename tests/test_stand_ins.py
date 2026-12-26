import re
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
