import json
import plistlib
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest import mock

from scripts import mac_check

ROOT = Path(__file__).resolve().parents[1]
WORKFLOW = (ROOT / ".github/workflows/ci.yml").read_text(encoding="utf-8")
EVERYTHING = dict.fromkeys(("rust", "flutter", "macos_app", "installer", "macos_rust", "macos_liquid"), "true")
APP_TESTS = "xcodebuild test -scheme Runner -destination 'platform=macOS' LIQUID_TEST_IDENTITY=.tests"


def changed(old, new):
    assert WORKFLOW.count(old) == 1, old
    return WORKFLOW.replace(old, new)


def names(steps, *kinds):
    return [step["name"] for step in steps if step["kind"] in kinds]


class MacCheckTest(unittest.TestCase):
    def test_every_step_of_both_mac_jobs_runs_or_is_named_as_left_out(self) -> None:
        self.assertEqual(mac_check.mac_jobs(WORKFLOW), ["macos-rust", "macos-liquid"])
        for job in mac_check.mac_jobs(WORKFLOW):
            with self.subTest(job=job):
                steps = mac_check.plan(WORKFLOW, job, EVERYTHING)
                self.assertEqual([step["name"] for step in steps], list(mac_check.all_steps(WORKFLOW)[job]))
                self.assertEqual(names(steps, "unselected"), [])
        self.assertEqual(names(steps, "github", "app-tests"), ["Run the Liquid macOS app tests", "Start the Liquid macOS app"])

    def test_a_step_added_to_a_mac_job_runs_without_a_change_here(self) -> None:
        old = "      - name: Check the Liquid key helper\n"
        workflow = changed(old, f"      - name: New check\n        working-directory: liquid\n        run: |\n          one\n          two\n\n{old}")
        steps = mac_check.plan(workflow, "macos-liquid", EVERYTHING)
        self.assertIn({"name": "New check", "kind": "run", "command": "one\ntwo", "folder": "liquid"}, steps)

    def test_a_step_it_cannot_run_as_github_does_is_refused(self) -> None:
        old = "        run: sh liquid/app/macos/LiquidKey/test.sh\n"
        for new in ("        uses: some/action@1\n", f"        shell: pwsh\n{old}", f"        env:\n          A: b\n{old}",
                    f"        continue-on-error: true\n{old}", "        run: echo ${{ github.sha }}\n"):
            with self.subTest(step=new), self.assertRaises(mac_check.Refused):
                mac_check.plan(changed(old, new), "macos-liquid", EVERYTHING)
        job = "    name: Liquid (xcode-27)\n"
        with self.assertRaises(mac_check.Refused):
            mac_check.plan(changed(job, job + "    container: image\n"), "macos-liquid", EVERYTHING)
        with self.assertRaises(mac_check.Refused):
            mac_check.plan(changed("      - *pub-get\n\n      # The Linux shards", "      - *pub-get\n      - *pub-get\n\n      # The Linux shards"),
                           "macos-liquid", EVERYTHING)

    def test_the_job_gets_the_environment_of_the_workflow(self) -> None:
        found = mac_check.job_environment(WORKFLOW, "macos-liquid", "abc")
        self.assertEqual((found["GATE_BASE"], found["CARGO_PROFILE_DEV_DEBUG"]), ("abc", "0"))
        self.assertIn(f"  COVERAGE_EXCLUSIONS: '{found['COVERAGE_EXCLUSIONS']}'\n", WORKFLOW)

    def check(self, job, scope, wait=None, fails=None):
        ran = []

        def start(command, folder):
            ran.append(command[-1] if command[0] == "bash" else command[1])
            if fails and fails in ran[-1]:
                raise subprocess.CalledProcessError(1, command)
            return 1000

        no_setup = dict.fromkeys(mac_check.SETUP)
        with mock.patch.multiple(mac_check, scopes=lambda *_: {**scope, "base": "abc"}, SETUP=no_setup, said=lambda *_: "Xcode 1",
                                 app_tests=lambda command, folder, start, wait: wait), mock.patch.dict("os.environ"):
            return ran, mac_check.check(ROOT, job, "abc", None, start, wait)

    def test_only_selected_steps_run_and_what_is_left_out_is_named(self) -> None:
        with tempfile.TemporaryFile("w") as output, mock.patch("sys.stdout", output):
            ran, result = self.check("macos-rust", {**EVERYTHING, "rust": "false"})
            self.assertEqual([len(ran), result["result"], result["missing"]], [1, "passed", []])
            self.assertEqual([step["seconds"] for step in result["steps"]], [-1000])
            ran, result = self.check("macos-rust", {**EVERYTHING, "macos_rust": "false"})
            self.assertEqual((ran, result["result"]), ([], "not selected"))
            ran, result = self.check("macos-liquid", EVERYTHING)
            self.assertEqual((result["job"], result["result"]), ("Liquid (xcode-27)", "passed"))
            self.assertEqual([step["name"] for step in result["missing"]], ["Start the Liquid macOS app"])
            self.assertNotIn("start.sh", "".join(ran))
            ran, result = self.check("macos-liquid", EVERYTHING, wait="not shown to be harmless")
            self.assertEqual((result["result"], result["missing"][0]["why"]), ("incomplete", "not shown to be harmless"))
            with self.assertRaises(subprocess.CalledProcessError):
                self.check("macos-liquid", EVERYTHING, fails="LiquidKey")

    def app_tests(self, identity, variables, wait=None):
        started = []
        with tempfile.TemporaryDirectory() as folder, mock.patch.object(mac_check, "forget_test_app") as forget:
            products = Path(folder, "build/macos-tests/Build/Products")

            def start(command, _):
                started.append(command)
                if command[1] == "build-for-testing":
                    contents = products / "Debug/Liquid.app/Contents"
                    contents.mkdir(parents=True)
                    (contents / "Info.plist").write_bytes(plistlib.dumps({"CFBundleIdentifier": identity}))
                    target = {"TestHostPath": "__TESTROOT__/Debug/Liquid.app", "EnvironmentVariables": variables}
                    run = {"TestConfigurations": [{"TestTargets": [target]}]}
                    (products / "Runner.xctestrun").write_bytes(plistlib.dumps(run))

            why = mac_check.app_tests(APP_TESTS, Path(folder), start, wait)
            forget.assert_called_once_with(products)
        self.assertIn("LIQUID_TEST_IDENTITY=.tests", started[0])
        return why, [command[1] for command in started]

    def test_the_app_tests_start_only_a_host_that_uses_no_data_of_the_account(self) -> None:
        tests, harmless = "org.openequilibrium.liquid.tests", {"LIQUID_TESTS": "1"}
        self.assertEqual(self.app_tests(tests, harmless), (None, ["build-for-testing", "test-without-building"]))
        for identity, variables in (("org.openequilibrium.liquid", harmless), (tests, {}), (tests, {"LIQUID_TESTS": "0"})):
            why, started = self.app_tests(identity, variables)
            self.assertIn("this account's data", why)
            self.assertEqual(started, ["build-for-testing"])
        self.assertEqual(self.app_tests(tests, harmless, "later"), ("later", ["build-for-testing"]))

    def test_the_started_app_check_refuses_every_machine_but_githubs(self) -> None:
        done = subprocess.run(["sh", str(ROOT / "liquid/app/macos/RunnerTests/start.sh"), "/nowhere"], env={"PATH": "/usr/bin:/bin"},
                              capture_output=True, text=True)
        self.assertEqual((done.returncode, "GitHub's machines" in done.stderr), (2, True))

    def test_a_tool_that_is_not_the_pinned_one_is_refused(self) -> None:
        with mock.patch.object(mac_check, "said", lambda *_: "v1.0.0"), self.assertRaises(mac_check.Refused):
            mac_check.node(ROOT, WORKFLOW, [], None)
        with mock.patch.object(mac_check, "said", lambda *_: json.dumps({"frameworkVersion": "0.0.1"})), self.assertRaises(mac_check.Refused):
            mac_check.flutter(ROOT, WORKFLOW, [], None)
