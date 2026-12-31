import contextlib
import fcntl
import os
import plistlib
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

from scripts import mac_check

ROOT = Path(__file__).resolve().parents[1]
WORKFLOW = (ROOT / ".github/workflows/ci.yml").read_text(encoding="utf-8")
EVERYTHING = dict.fromkeys(("rust", "flutter", "macos_app", "installer", "macos_rust", "macos_liquid"), "true")


def names(steps, *kinds):
    return [step["name"] for step in steps if step["kind"] in kinds]


class MacCheckTest(unittest.TestCase):
    def test_every_step_of_both_mac_jobs_runs_or_is_named_as_left_out(self) -> None:
        left_out = {"macos-rust": ["Check Rust coverage on macOS"], "macos-liquid": [
            "Leave our own crates unoptimized in the app of these checks", "Run the Liquid macOS app tests", "Start the Liquid macOS app",
            *(f"{action} the Liquid macOS app as released" for action in ("Build", "Check", "Start"))]}
        self.assertEqual(mac_check.mac_jobs(WORKFLOW), list(left_out))
        for job, expected in left_out.items():
            with self.subTest(job=job):
                steps = mac_check.plan(WORKFLOW, job, EVERYTHING)
                self.assertEqual([step["name"] for step in steps], list(mac_check.all_steps(WORKFLOW)[job]))
                self.assertEqual(names(steps, "github", "app-tests", "unselected"), expected)
                self.assertEqual(names(steps, "on-failure"), ["Say why the Liquid macOS app tests failed"] if job == "macos-liquid" else [])
                self.assertEqual(names(steps, "setup"), [step["name"] for step in steps if step["name"] in mac_check.SETUP])
                self.assertTrue(mac_check.job_selected(WORKFLOW, job, EVERYTHING))

    def app_tests(self, identity, variables, wait=None):
        [command] = [step["command"] for step in mac_check.plan(WORKFLOW, "macos-liquid", EVERYTHING) if step["kind"] == "app-tests"]
        started = []
        with (tempfile.TemporaryDirectory() as folder, mock.patch.object(mac_check, "forget_test_app") as forget,
              mock.patch.object(mac_check, "unregister") as unregister, self.home() as home):
            products = Path(folder, "build/macos-tests/Build/Products")
            products.mkdir(parents=True)
            (products / "Runner_older.xctestrun").write_bytes(plistlib.dumps({}))
            older = Path(folder, "build/macos-tests.xcresult")
            older.mkdir()

            def taken():
                with open(home / f"Library/Caches/{mac_check.TEST_IDENTITY}.lock", "a") as lock:
                    try:
                        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
                    except BlockingIOError:
                        return True
                return False

            def tested(command, check):
                self.assertEqual((check, taken()), (True, True))
                started.append(command)

            def start(command, _):
                self.assertFalse(taken(), f"{command} waits in the build queue with the lock")
                if command[:3] == own:
                    with mock.patch.object(subprocess, "run", tested):
                        return mac_check.owned(command[3:])
                started.append(command)
                if command[1] == "build-for-testing":
                    contents = products / "Debug/Liquid.app/Contents"
                    contents.mkdir(parents=True)
                    (contents / "Info.plist").write_bytes(plistlib.dumps({"CFBundleIdentifier": identity}))
                    target = {"TestHostPath": "__TESTROOT__/Debug/Liquid.app", "EnvironmentVariables": variables}
                    run = {"TestConfigurations": [{"TestTargets": [target]}]}
                    (products / "Runner.xctestrun").write_bytes(plistlib.dumps(run))

            own = [sys.executable, str(ROOT / "scripts/mac_check.py"), mac_check.OWNED]
            forget.side_effect = lambda: self.assertTrue(taken())
            why = mac_check.app_tests(command, Path(folder), start, wait)
            self.assertEqual(forget.call_count, 0 if why else 1)
            unregister.assert_called_once_with(products)
            self.assertFalse(older.exists())
        options = ["-workspace", "macos/Runner.xcworkspace", "-scheme", "Runner", "-destination", "platform=macOS", "LIQUID_TEST_IDENTITY=.tests"]
        build = ["xcodebuild", "build-for-testing", *options, "-derivedDataPath", str(Path(folder, "build/macos-tests"))]
        run = ["xcodebuild", "test-without-building", "-xctestrun", str(products / "Runner.xctestrun"), "-destination", "platform=macOS",
               "-resultBundlePath", "build/macos-tests.xcresult"]
        self.assertEqual(started, [build] if why else [build, run])
        return why

    @contextlib.contextmanager
    def home(self):
        with tempfile.TemporaryDirectory() as folder, mock.patch.dict("os.environ", {"HOME": folder}):
            Path(folder, "Library/Caches").mkdir(parents=True)
            yield Path(folder)

    def test_the_app_tests_start_only_a_host_that_uses_no_data_of_the_account(self) -> None:
        tests, harmless = "org.openequilibrium.liquid.tests", {"LIQUID_TESTS": "1"}
        self.assertIsNone(self.app_tests(tests, harmless))
        for identity, variables in (("org.openequilibrium.liquid", harmless), (tests, {}), (tests, {"LIQUID_TESTS": "0"})):
            self.assertIsNotNone(self.app_tests(identity, variables))
        self.assertEqual(self.app_tests(tests, harmless, "later"), "later")

    def test_the_started_app_check_refuses_every_machine_but_githubs(self) -> None:
        done = subprocess.run(["sh", str(ROOT / "liquid/app/macos/RunnerTests/start.sh"), "/nowhere"], env={"PATH": "/usr/bin:/bin"},
                              capture_output=True, text=True)
        self.assertEqual((done.returncode, "GitHub's machines" in done.stderr), (2, True))
