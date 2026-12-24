import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
GRAPHICS = json.dumps({"SPDisplaysDataType": [{"sppci_model": "Apple Virtual", "spdisplays_mtlgpufamilysupport": "metal3"}, {"sppci_model": "Other"}]})
TOOLS = {"sw_vers": 'case "$1" in -productVersion) echo 27.0.1;; -buildVersion) echo 26A434;; esac',
         "system_profiler": 'cat "$HERE/graphics"',
         "xcrun": '[ "$1 $2 $3" = "xcresulttool get test-results" ] || exit 2; [ -f "$HERE/$4" ] || { echo "cannot read" >&2; exit 1; }; '
                  'cat "$HERE/$4"; [ "$4" != test-details ] || echo " $6"'}


def case(name, *messages):
    said = [{"nodeType": "Failure Message", "name": message, "sourceLocation": {"filePath": "/work/RunnerTests.swift", "lineNumber": line}}
            for line, message in enumerate(messages, 1)]
    return {"nodeType": "Test Case", "nodeIdentifier": f"RunnerTests/{name}()", "name": f"{name}()",
            "result": "Failed" if said else "Passed", **({"children": said} if said else {})}


def tests(*cases):
    suite = {"nodeType": "Test Suite", "name": "RunnerTests", "children": list(cases)}
    return json.dumps({"testNodes": [{"nodeType": "Test Plan", "name": "Test Scheme Action", "children": [suite]}], "devices": []})


@unittest.skipIf(os.name == "nt", "xcresulttool exists on macOS only")
class NativeTestFailuresTest(unittest.TestCase):
    def said(self, exists=True, graphics=GRAPHICS, **answers):
        with tempfile.TemporaryDirectory() as folder:
            bundle = Path(folder, "result.xcresult")
            if exists:
                bundle.mkdir()
            for name, answer in {"graphics": graphics, **answers}.items():
                Path(folder, name.replace("_", "-")).write_text(answer)
            for name, script in TOOLS.items():
                Path(folder, name).write_text(f'#!/bin/sh\nHERE="{folder}"\n{script}\n')
                Path(folder, name).chmod(0o755)
            done = subprocess.run([sys.executable, "scripts/native_test_failures.py", str(bundle)], cwd=ROOT, capture_output=True, text=True,
                                  env={**os.environ, "PATH": f"{folder}:/usr/bin:/bin"})
        self.assertEqual((done.returncode, done.stderr), (0, ""))
        return done.stdout.splitlines()

    def test_the_machine_and_each_failed_assertion_are_said_on_one_line_each(self) -> None:
        red = case("testRed", '("a\nb") is not equal to ("c")', "count")
        self.assertEqual(self.said(tests=tests(case("testGreen"), red)),
                         ["macOS 27.0.1 (26A434)", "Graphics: Apple Virtual (metal3), Other (no Metal)",
                          'RunnerTests/testRed() RunnerTests.swift:1: ("a b") is not equal to ("c")', "RunnerTests/testRed() RunnerTests.swift:2: count"])
        self.assertEqual([self.said(tests=tests(red), graphics=said)[1] for said in ('{"SPDisplaysDataType": []}', "no JSON")],
                         ["Graphics: none", "Graphics: unknown"])

    def test_long_and_many_messages_are_cut(self) -> None:
        self.assertLess(len(self.said(tests=tests(case("testLong", "a" * 100_000)))[2]), 2100)
        many = self.said(tests=tests(case("testMany", *["one"] * 70)))
        self.assertEqual((len(many), many[-1]), (53, "and 20 more"))

    def test_a_result_of_another_shape_is_shown_as_it_is(self) -> None:
        summary = json.dumps({"testFailures": [{"testIdentifierString": "RunnerTests/testRed()"}] * 2, "result": "Failed"})
        for unread in (tests(case("testGreen")), '{"testNodes": [{"kind": "Test Case"}]}', "[]", "no JSON"):
            with self.subTest(tests=unread):
                self.assertEqual(self.said(tests=unread, summary=summary, test_details="crashed")[3:], [summary, "crashed RunnerTests/testRed()"])
        self.assertEqual(self.said()[3:], ["cannot read"])
        self.assertEqual(self.said(summary='{"other": 1}')[3:], ['{"other": 1}'])
        self.assertLess(len("".join(self.said(summary="a" * 100_000))), 8300)

    def test_a_missing_result_is_one_line_and_no_error(self) -> None:
        self.assertEqual(self.said(exists=False), ["The app tests left no result: an earlier step failed."])


if __name__ == "__main__":
    unittest.main()
