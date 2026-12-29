import contextlib
import fcntl
import io
import json
import os
import plistlib
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

from git_fixture import git_environment
from scripts import mac_check

ROOT = Path(__file__).resolve().parents[1]
WORKFLOW = (ROOT / ".github/workflows/ci.yml").read_text(encoding="utf-8")
EVERYTHING = dict.fromkeys(("rust", "flutter", "macos_app", "installer", "macos_rust", "macos_liquid"), "true")


def changed(old, new):
    assert WORKFLOW.count(old) == 1, old
    return WORKFLOW.replace(old, new)


def names(steps, *kinds):
    return [step["name"] for step in steps if step["kind"] in kinds]


class MacCheckTest(unittest.TestCase):
    def test_every_step_of_both_mac_jobs_runs_or_is_named_as_left_out(self) -> None:
        left_out = {"macos-rust": ["Check Rust coverage on macOS"], "macos-liquid": ["Run the Liquid macOS app tests", "Start the Liquid macOS app"]}
        self.assertEqual(mac_check.mac_jobs(WORKFLOW), list(left_out))
        for job, expected in left_out.items():
            with self.subTest(job=job):
                steps = mac_check.plan(WORKFLOW, job, EVERYTHING)
                self.assertEqual([step["name"] for step in steps], list(mac_check.all_steps(WORKFLOW)[job]))
                self.assertEqual(names(steps, "github", "app-tests", "unselected"), expected)
                self.assertEqual(names(steps, "on-failure"), ["Say why the Liquid macOS app tests failed"] if job == "macos-liquid" else [])
                self.assertEqual(names(steps, "setup"), [step["name"] for step in steps if step["name"] in mac_check.SETUP])
                self.assertTrue(mac_check.job_selected(WORKFLOW, job, EVERYTHING))

    def test_a_step_added_to_a_mac_job_runs_without_a_change_here(self) -> None:
        old = "      - name: Check the Liquid app worker\n"
        workflow = changed(old, f"      - name: New check\n        working-directory: liquid\n        run: |\n          one\n          two\n\n{old}")
        steps = mac_check.plan(workflow, "macos-liquid", EVERYTHING)
        self.assertIn({"name": "New check", "kind": "run", "command": "one\ntwo", "folder": "liquid"}, steps)

    def refused(self, old, new, job="macos-liquid"):
        with self.subTest(old=old, new=new), self.assertRaises(mac_check.Refused):
            workflow = changed(old, new)
            mac_check.job_selected(workflow, job, EVERYTHING)
            mac_check.plan(workflow, job, EVERYTHING)
            mac_check.job_environment(workflow, job, "abc")

    def test_a_step_it_cannot_run_as_github_does_is_refused(self) -> None:
        old = "        run: node scripts/run-python.mjs -m unittest discover -s tests -p test_macos_app_worker.py\n"
        for new in ("        uses: some/action@1\n", f"        shell: pwsh\n{old}", f"        env:\n          A: b\n{old}",
                    f"        continue-on-error: true\n{old}", "        run: echo ${{ github.sha }}\n",
                    "        run: xcodebuild test -scheme Runner\n", "        run: |\n          true\n          xcodebuild test-without-building\n",
                    "        run: sh liquid/app/macos/RunnerTests/start.sh app\n"):
            self.refused(old, new)
        self.refused("      - *pub-get\n\n      # The Linux shards", "      - *pub-get\n      - *pub-get\n\n      # The Linux shards")
        self.refused("        run: sh liquid/app/macos/RunnerTests/start.sh ", "        run: sh other.sh ")

    def test_a_setup_step_that_does_something_else_is_refused(self) -> None:
        self.refused("        wait-all:\n", "        run: exit 1\n")
        self.refused("        run: &drop-sources-run rm", "        run: &drop-sources-run exit 1; rm")
        self.refused('          t3="$(node scripts/install-t3.mjs', '          exit 1\n          t3="$(node scripts/install-t3.mjs', "macos-rust")
        self.refused("          persist-credentials: false\n", "          persist-credentials: false\n          ref: other\n")
        self.refused("        wait-all:\n", "        wait-all:\n        continue-on-error: true\n")

    def test_a_condition_or_job_setting_it_does_not_know_is_refused(self) -> None:
        condition = "    if: needs.scope.outputs.macos_liquid == 'true'\n"
        for new in ("    if: false\n", "    if: github.event_name == 'push'\n", "    if: failure()\n", "", condition.replace("macos_liquid", "other"), condition.replace("==", "!="),
                    f"{condition}    container: image\n", f"{condition}    strategy:\n      matrix:\n        a: [1]\n"):
            self.refused(condition, new)
        self.refused("\njobs:\n", "\ndefaults:\n  run:\n    shell: sh\n\njobs:\n")
        self.refused("    name: Liquid (xcode-27)\n    needs: scope\n", "    name: Liquid (xcode-27)\n    needs: [scope, test]\n")
        key = "      - name: Check the Liquid app worker\n        if: needs.scope.outputs.macos_app == 'true' || github.event_name == 'push'\n"
        self.refused(key, key.replace("macos_app", "other"))
        self.refused(key, key.replace("push", "pull_request"))
        for name in ("Run the Liquid macOS app tests", "Start the Liquid macOS app"):
            step = f"      - name: {name}\n        if: needs.scope.outputs.macos_app == 'true' || github.event_name == 'push'\n"
            self.refused(step, f"      - name: {name}\n        if: failure()\n")
        self.assertFalse(mac_check.job_selected(WORKFLOW, "macos-liquid", {**EVERYTHING, "macos_liquid": "false"}))

    def test_yaml_is_read_as_github_reads_it_or_refused(self) -> None:
        old = "        run: node scripts/run-python.mjs -m unittest discover -s tests -p test_macos_app_worker.py\n"
        for new in (">-\n          echo ok\n\n          exit 1", ">-\n          echo ok\n            exit 1", ">\n          exit 1", "|-\n          exit 1",
                    '"exit 1"', "'exit 1'", "*other", "&name exit 1", "echo ok # exit 1", "echo ok\n          exit 1"):
            self.refused(old, f"        run: {new}\n")
        workflow = changed(old, "        run: >-\n          echo\n          ok\n\n")
        self.assertIn("echo ok", [step.get("command") for step in mac_check.plan(workflow, "macos-liquid", EVERYTHING)])
        for text, read in (('"a b"', "a b"), ("'it''s'", "it's"), ("plain", "plain"), ("07.x", "07.x")):
            workflow = WORKFLOW.replace("      GATE_BASE: ${{ needs.scope.outputs.base }}\n", f"      GATE_BASE: ${{{{ needs.scope.outputs.base }}}}\n\n      A: {text}\n")
            self.assertEqual(mac_check.job_environment(workflow, "macos-liquid", "abc")["A"], read)
        for text in ('"a\\n"', "1.10", "0x10", "010", "True", "~", "[a]", "a # b", "|", "${{ github.sha }}"):
            with self.subTest(value=text), self.assertRaises(mac_check.Refused):
                mac_check.job_environment(changed("  ZIG_VERSION: 0.16.0\n", f"  ZIG_VERSION: {text}\n"), "macos-liquid", "abc")
        self.refused("    env:\n      GATE_BASE: ${{ needs.scope.outputs.base }}\n    steps:\n      - *checkout\n      - *node\n      - *restore-native",
                     "    env: *shared\n    steps:\n      - *checkout\n      - *node\n      - *restore-native")

    def test_the_job_gets_the_environment_of_the_workflow(self) -> None:
        found = mac_check.job_environment(WORKFLOW, "macos-liquid", "abc")
        self.assertEqual((found["GATE_BASE"], found["ZIG_VERSION"]), ("abc", "0.16.0"))
        self.assertIn(f"  COVERAGE_EXCLUSIONS: '{found['COVERAGE_EXCLUSIONS']}'\n", WORKFLOW)

    def check(self, job, scope, wait=None, fails=None, commits=({"head": "h", "base": "abc", "tree": "t"},) * 2, xcode="Xcode 27.3", ran=None, windows=("", ""), output=None):
        ran, windows = [] if ran is None else ran, iter(windows)

        def start(command, folder):
            ran.append(command[-1] if command[0] == "bash" else command[1])
            if fails and fails in ran[-1]:
                raise subprocess.CalledProcessError(1, command)
            return 1000

        def said(_, *command):
            if command[0] == "xcrun":
                return next(windows)
            return xcode if command[0] == "xcodebuild" else json.dumps({"flutter": ["test"]})

        no_setup = {name: (shape, None) for name, (shape, _) in mac_check.SETUP.items()}
        with (mock.patch.multiple(mac_check, scopes=lambda *_: {**scope, "base": "abc"}, SETUP=no_setup, said=said,
                                  commit=mock.Mock(side_effect=commits), app_tests=lambda command, folder, start, wait: wait),
              contextlib.redirect_stdout(output or io.StringIO())):
            return ran, mac_check.check(ROOT, job, "abc", None, start, wait)

    def test_only_selected_steps_run_and_what_is_left_out_is_named(self) -> None:
        before = dict(os.environ)
        ran, result = self.check("macos-rust", {**EVERYTHING, "rust": "false"})
        self.assertEqual([len(ran), result["result"], result["missing"]], [1, "passed", []])
        self.assertEqual([step["seconds"] for step in result["steps"]], [-1000])
        self.assertEqual(result["unselected"], ["Check lints on macOS", "Run the affected Rust tests on macOS", "Check Rust coverage on macOS"])
        self.assertEqual((result["head"], result["base"], result["tree"]), ("h", "abc", "t"))
        ran, result = self.check("macos-rust", {**EVERYTHING, "macos_rust": "false"})
        self.assertEqual((ran, result["result"]), ([], "not selected"))
        ran, result = self.check("macos-liquid", EVERYTHING)
        self.assertEqual((result["job"], result["result"]), ("Liquid (xcode-27)", "passed"))
        self.assertEqual([step["name"] for step in result["missing"]], ["Start the Liquid macOS app"])
        self.assertNotIn("start.sh", "".join(ran))
        ran, result = self.check("macos-liquid", EVERYTHING, wait="not shown to be harmless")
        self.assertEqual((result["result"], result["missing"][0]["why"]), ("incomplete", "not shown to be harmless"))
        with self.assertRaises(subprocess.CalledProcessError):
            self.check("macos-liquid", EVERYTHING, fails="app_worker")
        self.assertEqual(dict(os.environ), before)

    def test_what_github_runs_after_a_failure_runs_only_then(self) -> None:
        ran, result = self.check("macos-liquid", EVERYTHING)
        self.assertNotIn("native_test_failures.py", "".join(ran))
        self.assertNotIn("Say why the Liquid macOS app tests failed", json.dumps(result))
        ran = []
        with self.assertRaises(subprocess.CalledProcessError):
            self.check("macos-liquid", EVERYTHING, fails="app_worker", ran=ran)
        self.assertEqual(["app_worker" in ran[-2], "native_test_failures.py" in ran[-1]], [True, True])

    def test_questions_of_macos_a_run_leaves_on_the_screen_are_counted_even_after_a_failure(self) -> None:
        windows = ("SecurityAgent 7", "SecurityAgent 7\nFontRegistryUIAgent 9\nSecurityAgent 11\nFontRegistryUIAgent 12")
        said = "mac-check: 3 new windows of macOS wait for an answer: 2 FontRegistryUIAgent, 1 SecurityAgent"
        output = io.StringIO()
        _, result = self.check("macos-rust", EVERYTHING, windows=windows, output=output)
        self.assertEqual((result["questions"], said in output.getvalue()), (["FontRegistryUIAgent"] * 2 + ["SecurityAgent"], True))
        output = io.StringIO()
        with self.assertRaises(subprocess.CalledProcessError):
            self.check("macos-liquid", EVERYTHING, fails="app_worker", windows=windows, output=output)
        self.assertIn(said, output.getvalue())
        output = io.StringIO()
        _, result = self.check("macos-rust", EVERYTHING, windows=("SecurityAgent 7", ""), output=output)
        self.assertEqual((result["questions"], "wait for an answer" in output.getvalue()), ([], False))

    def test_another_xcode_or_a_commit_that_changed_meanwhile_gives_no_result(self) -> None:
        with self.assertRaises(mac_check.Refused):
            self.check("macos-rust", EVERYTHING, xcode="Xcode 28.0")
        one = {"head": "h", "base": "abc", "tree": "t"}
        for later in ({**one, "head": "other"}, mac_check.Refused("the tree has changes")):
            with self.assertRaises(mac_check.Refused):
                self.check("macos-rust", EVERYTHING, commits=(one, later))

    def test_only_a_clean_commit_that_contains_the_base_is_checked_against_that_base(self) -> None:
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)

            def git(*args):
                return subprocess.run(["git", "-c", "user.name=Mac", "-c", "user.email=mac@example.invalid", "-c", "commit.gpgSign=false", *args],
                                      cwd=root, env=git_environment(), check=True, capture_output=True, text=True).stdout.strip()

            def save(name):
                (root / name).parent.mkdir(parents=True, exist_ok=True)
                (root / name).write_text(name)
                git("add", "--all")
                git("commit", "--quiet", "-m", name)
                return git("rev-parse", "HEAD")

            git("init", "--quiet", "--initial-branch=main")
            (root / "scripts").mkdir()
            for script in ("ci-product-scope.mjs", "ci-main.mjs"):
                shutil.copy(ROOT / "scripts" / script, root / "scripts" / script)
            base = save("README.md")
            git("checkout", "--quiet", "-b", "side")
            save("docs/side.md")
            git("checkout", "--quiet", "main")
            save("liquid/liquid-core/src/lib.rs")
            git("merge", "--quiet", "--no-ff", "-m", "Merge", "side")
            self.assertEqual({key: value for key, value in mac_check.scopes(root, base).items() if key in ("base", "rust", "macos_rust")},
                             {"base": base, "rust": "true", "macos_rust": "true"})
            head, tree = git("rev-parse", "HEAD"), git("rev-parse", "HEAD^{tree}")
            self.assertEqual(mac_check.commit(root, base), {"head": head, "base": base, "tree": tree})
            (root / "forgotten.rs").write_text("")
            with self.assertRaises(mac_check.Refused):
                mac_check.commit(root, base)
            (root / "forgotten.rs").unlink()
            (root / "README.md").write_text("changed")
            with self.assertRaises(mac_check.Refused):
                mac_check.commit(root, base)
            git("checkout", "--quiet", "--", "README.md")
            newer = save("newer.md")
            git("reset", "--quiet", "--hard", head)
            with self.assertRaises(mac_check.Refused):
                mac_check.commit(root, newer)

    def test_a_result_holds_for_the_same_tree_with_no_further_step_or_app_test(self) -> None:
        old = {"tree": "t", "base": "a", "selected": ["one", "two"], "flutter": ["test"]}
        for change, expected in (({"base": "b"}, True), ({"selected": ["one"]}, True), ({"flutter": ["test/a_test.dart"]}, True),
                                 ({"tree": "u"}, False), ({"selected": ["one", "three"]}, False)):
            with self.subTest(change=change):
                self.assertEqual(mac_check.covers(old, {**old, **change}), expected)
        named = {**old, "flutter": ["test/a_test.dart"]}
        self.assertEqual([mac_check.covers(named, asked) for asked in (named, old)], [True, False])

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
            self.assertIn("this account's data", self.app_tests(identity, variables))
        self.assertEqual(self.app_tests(tests, harmless, "later"), "later")

    def test_the_started_app_check_refuses_every_machine_but_githubs(self) -> None:
        done = subprocess.run(["sh", str(ROOT / "liquid/app/macos/RunnerTests/start.sh"), "/nowhere"], env={"PATH": "/usr/bin:/bin"},
                              capture_output=True, text=True)
        self.assertEqual((done.returncode, "GitHub's machines" in done.stderr), (2, True))

    def test_a_tool_that_is_not_the_pinned_one_is_refused(self) -> None:
        with mock.patch.object(mac_check, "said", lambda *_: "v1.0.0"), self.assertRaises(mac_check.Refused):
            mac_check.node(ROOT, WORKFLOW, [], None)
        with mock.patch.object(mac_check, "said", lambda *_: json.dumps({"frameworkVersion": "0.0.1"})), self.assertRaises(mac_check.Refused):
            mac_check.flutter(ROOT, WORKFLOW, [], None)
