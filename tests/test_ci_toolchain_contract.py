import json
import os
import re
import shutil
import subprocess
import tarfile
import tempfile
import tomllib
import unittest
from pathlib import Path

from scripts.mac_check import all_steps, field, jobs, run_text


ROOT = Path(__file__).resolve().parents[1]
ACTIONS = {"actions/checkout", "actions/setup-node", "actions/cache", "actions/upload-artifact", "actions/download-artifact",
           "taiki-e/install-action"}
RUST = "needs.scope.outputs.rust == 'true'"
MAC_RUST, MAC_FLUTTER, MAC_APP, MAC_INSTALLER = (
    f"needs.scope.outputs.{scope} == 'true' || github.event_name == 'push'" for scope in ("rust", "flutter", "macos_app", "installer"))
FIRST_ON_MAIN = "github.ref == 'refs/heads/main' && strategy.job-index == 0"
CLIPPY = "cargo clippy --locked --workspace --all-targets --all-features -- -D warnings"
EXCLUSIONS = (r"((^|[\\/])(tests?|src[\\/]tests\.rs)([\\/]|$)|liquid[\\/]liquid-bridge[\\/]src[\\/]frb_generated\.rs$"
              r"|meta-harness[\\/]meta-harness-cli[\\/]src[\\/]main\.rs$)")
STUB_CARGO = """#!/bin/sh
printf '%s|%s\\n' "${SHOW_ENV:-}" "$*" >> "$STUB_LOG"
case "$*" in
  "llvm-cov show-env --sh") echo "export SHOW_ENV=1" ;;
  metadata*) echo "$STUB_METADATA" ;;
  *"$STUB_FAIL"*) [ -n "$STUB_FAIL" ] && exit 1 ;;
esac
case "$*" in
  "llvm-cov clean"*) grep -qs "^Signature: 8a477f597d28d172789f06886806bc55" target/CACHEDIR.TAG && rm -rf target/debug ;;
  *--partition*) mkdir -p target/debug/deps; echo object > target/debug/deps/tests-1; chmod +x target/debug/deps/tests-1; echo "$SHARD" > target/run.profraw ;;
  "llvm-cov report"*) cat target/debug/deps/tests-1 target/*.profraw >> "$STUB_LOG" ;;
esac
exit 0
"""
STUB_FLUTTER = """#!/bin/sh
printf '|%s\\n' "$*" >> "$STUB_LOG"
mkdir -p coverage
report=/dev/null
for arg; do
  case "$arg" in
    json:*) report="${arg#json:}"; : > "$report" ;;
    "$STUB_ABSENT") ;;
    test/*)
      id=$((id + 1)); skipped=false; [ "$arg" = "$STUB_SKIPPED" ] && skipped=true
      printf '{"type":"suite","suite":{"id":%s,"path":"%s/%s"}}\\n' $id "$PWD" "$arg" >> "$report"
      printf '{"type":"testStart","test":{"id":%s,"suiteID":%s,"name":"loading"}}\\n{"type":"testDone","testID":%s,"hidden":true,"skipped":false}\\n' "1$id" $id "1$id" >> "$report"
      printf '{"type":"testStart","test":{"id":%s,"suiteID":%s,"name":"works"}}\\n{"type":"testDone","testID":%s,"hidden":false,"skipped":%s}\\n' "2$id" $id "2$id" $skipped >> "$report" ;;
  esac
done
printf 'SF:lib/a.dart\\nDA:1,%s\\nDA:2,%s\\nLF:2\\nLH:0\\nend_of_record\\n' $STUB_HITS > coverage/lcov.info
"""
STUB_ZSTD = '#!/bin/sh\nif [ "$1" = -dc ]; then cat "$2"; else cat > "$4"; fi\n'
STUB_RUSTC = """#!/bin/sh
echo "$(dirname "$0")/sysroot"
"""
STUB_PROFDATA = """#!/bin/sh
[ "$2" = --failure-mode=all ] && cat "$6" > "$5"
"""
GATES = {
    "Check lints": ("checks", RUST, CLIPPY),
    "Check lints on macOS": ("macos-rust", MAC_RUST, CLIPPY),
    "Check formatting": ("checks", RUST, "cargo fmt --all --check"),
    "Check RustSec advisories": ("checks", RUST, "cargo audit"),
    "Check dependency policy": ("checks", RUST, "cargo deny check"),
    "Check Node advisories": ("checks", "needs.scope.outputs.product == 'true'", "pnpm audit"),
    "Render HTML docs": ("checks", None, "node scripts/check-html-render.mjs"),
    "Run repository tooling tests": ("checks", None, "node scripts/gate.mjs --ci python"),
    "Run a shard of the Rust tests": ("test", None, "node scripts/gate.mjs --ci rust-shard"),
    "Check Rust coverage": ("test-coverage", None, "node scripts/gate.mjs --ci rust-coverage"),
    "Run the affected Rust tests on macOS": ("macos-rust", f"{RUST} && github.event_name != 'push'", "node scripts/gate.mjs --ci rust"),
    "Check Rust coverage on macOS": ("macos-rust", "github.event_name == 'push'", "node scripts/gate.mjs --ci coverage"),
    "Check the Meta-Harness installer on macOS": (
        "macos-rust", MAC_INSTALLER, "node scripts/run-python.mjs -m unittest discover -s tests -p test_meta_harness_install.py"),
    "Run Meta-Harness tests on Windows": ("windows", None, "node scripts/gate.mjs --ci windows"),
    "Analyze the Liquid app": ("liquid-checks", None, "flutter analyze"),
    "Build the Liquid Linux app": ("liquid-checks", None, "flutter build linux --debug"),
    "Check that the Linux app ships no test entry": (
        "liquid-checks", None, "node scripts/run-python.mjs scripts/check_release_bundle.py liquid/app/build/linux/x64/debug/bundle"),
    "Start the Liquid Linux app": (
        "liquid-checks", None, "sh liquid/app/linux/start.sh liquid/app/build/linux/x64/debug/bundle\n"
                               "GDK_GL=disable sh liquid/app/linux/start.sh liquid/app/build/linux/x64/debug/bundle"),
    "Run a shard of the Liquid app tests": ("liquid", None, "node scripts/gate.mjs --ci dart-shard"),
    "Check the Liquid app coverage": ("liquid-coverage", None, "node scripts/gate.mjs --ci dart-coverage"),
    "Run the platform-dependent Liquid app tests": ("macos-liquid", MAC_FLUTTER, "node scripts/gate.mjs --ci flutter-platform"),
    "Build the Liquid macOS app": ("macos-liquid", MAC_APP, "flutter build macos --debug"),
    "Check the Liquid app worker": (
        "macos-liquid", MAC_APP, "node scripts/run-python.mjs -m unittest discover -s tests -p test_macos_app_worker.py"),
    "Check that the app ships no test entry": ("macos-liquid", MAC_APP, "node scripts/run-python.mjs scripts/check_release_bundle.py "
                                               "liquid/app/build/macos/Build/Products/Debug/Liquid.app"),
    "Run the Liquid macOS app tests": ("macos-liquid", MAC_APP,
                                       "xcodebuild test -workspace macos/Runner.xcworkspace -scheme Runner -destination 'platform=macOS' "
                                       "-resultBundlePath build/macos-tests.xcresult LIQUID_TEST_IDENTITY=.tests"),
    "Build the Liquid macOS app as released": ("macos-liquid", "github.event_name == 'push'",
                                               "rm ~/.cargo/config.toml\nflutter build macos --release"),
    "Check the Liquid macOS app as released": ("macos-liquid", "github.event_name == 'push'", "node scripts/run-python.mjs "
                                               "scripts/check_release_bundle.py liquid/app/build/macos/Build/Products/Release/Liquid.app"),
    "Start the Liquid macOS app as released": ("macos-liquid", "github.event_name == 'push'", "sh liquid/app/macos/RunnerTests/start.sh "
                                               "liquid/app/build/macos/Build/Products/Release/Liquid.app"),
    "Say why the Liquid macOS app tests failed": ("macos-liquid", "failure()", "node scripts/run-python.mjs scripts/native_test_failures.py "
                                                  "liquid/app/build/macos-tests.xcresult"),
    "Start the Liquid macOS app": ("macos-liquid", MAC_APP, "sh liquid/app/macos/RunnerTests/start.sh "
                                   "liquid/app/build/macos/Build/Products/Debug/Liquid.app"),
}


def workflow_text() -> str:
    return (ROOT / ".github" / "workflows" / "ci.yml").read_text(encoding="utf-8")


def step_lines(workflow: str, name: str, job: str | None = None) -> list[str]:
    return next(steps[name] for other, steps in all_steps(workflow).items() if job in (None, other) and name in steps)


def step_run(workflow: str, name: str, job: str | None = None) -> str:
    return run_text(step_lines(workflow, name, job))


class CiWorkflowContractTest(unittest.TestCase):
    def test_gates_run_their_commands_where_selected(self) -> None:
        workflow = workflow_text()
        steps = all_steps(workflow)
        self.assertEqual([job for job, lines in jobs(workflow).items() if "    continue-on-error: true" in lines],
                         ["links", "runtime"])
        self.assertEqual(workflow.count("continue-on-error"), 2)
        hosts = {job: field(lines, "runs-on") for job, lines in jobs(workflow).items()}
        self.assertEqual({job: host for job, host in hosts.items() if host != "ubuntu-24.04"},
                         {"macos-rust": "xcode-27", "macos-liquid": "xcode-27", "windows": "windows-2025"})
        for name, (job, condition, command) in GATES.items():
            with self.subTest(step=name):
                self.assertEqual([other for other in steps if name in steps[other]], [job])
                self.assertEqual(field(steps[job][name], "if"), condition)
                self.assertEqual(step_run(workflow, name, job), command)
        app = list(steps["macos-liquid"])
        for later in ("Check that the app ships no test entry", "Run the Liquid macOS app tests",
                      "Start the Liquid macOS app"):
            self.assertLess(app.index("Build the Liquid macOS app"), app.index(later))
        self.assertIn(f"  COVERAGE_EXCLUSIONS: '{EXCLUSIONS}'\n", workflow)

    def test_every_shard_reports_to_the_job_that_judges_the_merged_coverage(self) -> None:
        workflow = workflow_text()
        for tests, judge, kind, path in (("test", "test-coverage", "rust", "target/shards"),
                                         ("liquid", "liquid-coverage", "dart", "liquid/app/coverage/shards")):
            with self.subTest(job=tests):
                lines = jobs(workflow)[tests]
                shards = json.loads(field(lines, "shard"))
                self.assertEqual(shards, list(range(1, len(shards) + 1)))
                self.assertIn("      fail-fast: false", lines)
                self.assertRegex("\n".join(lines), r"\n    env: (\*shard|&shard\n      SHARD: \$\{\{ matrix\.shard \}\}/\$\{\{ strategy\.job-total \}\})\n")
                self.assertIn(f"    needs: [scope, {tests}]", jobs(workflow)[judge])
                keep = next(step for step in all_steps(workflow)[tests].values() if "upload-artifact" in "".join(step))
                get = next(step for step in all_steps(workflow)[judge].values() if "download-artifact" in "".join(step))
                self.assertEqual((field(keep[1:], "name"), field(keep, "path"), field(keep, "if-no-files-found"), field(keep, "if")),
                                 (f"{kind}-coverage-${{{{ matrix.shard }}}}", path, "error", None))
                self.assertEqual((field(get, "pattern"), field(get, "path"), field(get, "merge-multiple")), (f"{kind}-coverage-*", path, "true"))

    def test_background_setup_finishes_before_the_first_check(self) -> None:
        for job, steps in all_steps(workflow_text()).items():
            background = [index for index, step in enumerate(steps.values()) if field(step, "background")]
            if background:
                with self.subTest(job=job):
                    done = list(steps).index("Finish the setup")
                    self.assertLess(max(background), done)
                    self.assertEqual(steps["Finish the setup"][1:2], ["        wait-all:"])
                    self.assertLess(done, min(list(steps).index(name) for name in GATES if name in steps
                                              and name != "Check the Meta-Harness installer on macOS"))

    def test_actions_downloads_and_versions_are_pinned_to_their_sources(self) -> None:
        workflow = workflow_text()
        uses = re.findall(r"uses: ([^@\s]+)@(\S+)", workflow)
        commits = {("/".join(action.split("/")[:2]), commit) for action, commit in uses}
        self.assertEqual(sorted(action for action, _ in commits), sorted(ACTIONS))
        for action, commit in commits:
            self.assertRegex(commit, "^[0-9a-f]{40}$", action)
        for step, pins in (
            ("Install pinned Flutter", ("FLUTTER_LINUX_SHA256", "FLUTTER_MACOS_ARM64_SHA256")),
            ("Install pinned lychee", ("LYCHEE_SHA256",)),
            ("Install pinned Zig and Ghostty source", ("ZIG_LINUX_X86_64_SHA256", "ZIG_MACOS_ARM64_SHA256")),
            ("Check the generated Liquid bridge", ("FRB_CODEGEN_SHA256",)),
        ):
            with self.subTest(step=step):
                for pin in pins:
                    self.assertRegex("\n".join(step_lines(workflow, step)), pin + r": [0-9a-f]{64}\n")
                self.assertRegex(step_run(workflow, step), r"sum (-a 256 )?--check --strict")
        self.assertRegex(step_run(workflow, "Install pinned cargo-expand"), r"^cargo install --locked cargo-expand@\d+\.\d+\.\d+$")
        self.assertRegex(workflow, r"\n  GHOSTTY_COMMIT: [0-9a-f]{40}\n")
        self.assertIn('rm -rf "$cache" && mkdir -p "$cache"\ngit init -q "$cache"',
                      step_run(workflow, "Install pinned Zig and Ghostty source"))
        pubspec = (ROOT / "liquid/app/pubspec.yaml").read_text(encoding="utf-8")
        self.assertIn(f"  flutter_rust_bridge: {re.search(r'FRB_VERSION: (\S+)', workflow)[1]}\n", pubspec)
        self.assertIn("    libghostty:\n      source: compile\n", pubspec)
        self.assertIn("liquid/app/pubspec.yaml", step_run(workflow, "Install pinned Flutter"))
        self.assertIn("rust-toolchain.toml", step_run(workflow, "Select pinned Rust"))
        self.assertEqual(field(step_lines(workflow, "Install pinned Node"), "node-version-file"), ".node-version")
        self.assertIn("engines.node", step_run(workflow, "Select minimum Node"))
        self.assertIn("packageManager", step_run(workflow, "Enable Corepack"))
        toolchains = []
        for path in ("rust-toolchain.toml", "liquid/liquid-bridge-library/rust-toolchain.toml"):
            with (ROOT / path).open("rb") as file:
                toolchains.append({k: v for k, v in tomllib.load(file)["toolchain"].items() if k != "targets"})
        self.assertEqual(toolchains[0], toolchains[1])
        self.assertNotIn(toolchains[0]["channel"], workflow)

    def test_caches_are_keyed_by_their_inputs_and_written_only_by_main(self) -> None:
        workflow = workflow_text()
        scope = step_lines(workflow, "Classify changes")
        self.assertIn("github.event_name == 'push'", field(scope, "GH_TOKEN"))
        self.assertEqual(field(scope, "RUST_HASH"), "${{ steps.rust-key.outputs.key }}")
        self.assertIn("      rust_key: ${{ steps.rust-key.outputs.key }}", jobs(workflow)["scope"])
        self.assertIn("node scripts/run-python.mjs scripts/rust_build_key.py", step_run(workflow, "Key the builds of foreign crates"))
        for job in ("liquid", "macos-liquid"):
            steps = list(all_steps(workflow)[job])
            self.assertLess(steps.index("Restore Rust build"), steps.index("Install pinned Zig and Ghostty source"))
        for restore, save, inputs in (
            ("Restore Rust build", "Save Rust build", ("needs.scope.outputs.rust_key",)),
            ("Restore native builds", "Save native builds",
             ("env.ZIG_VERSION", "env.GHOSTTY_COMMIT", "liquid/app/pubspec.yaml", "liquid/app/pubspec.lock")),
        ):
            with self.subTest(cache=restore):
                key, id_ = (field(step_lines(workflow, restore), name) for name in ("key", "id"))
                self.assertTrue(all(value in key for value in inputs), key)
                if id_ == "native":
                    self.assertTrue(key.endswith(field(scope, "NATIVE_HASH")))
                self.assertEqual(field(step_lines(workflow, save), "if"),
                                 f"{FIRST_ON_MAIN} && steps.{id_}.outputs.cache-hit != 'true'")
                self.assertEqual(field(step_lines(workflow, save), "key"), f"${{{{ steps.{id_}.outputs.cache-primary-key }}}}")

    def test_jobs_that_compile_the_bridge_restore_and_save_the_folder_its_hook_builds_into(self) -> None:
        workflow = workflow_text()
        hook = (ROOT / "liquid/app/hook/build.dart").read_text(encoding="utf-8")
        target = re.search(r"'CARGO_TARGET_DIR': input\.packageRoot\s*\.resolve\('([^']+)'\)", hook)[1]
        for job, builds in (("liquid", ("Run a shard of the Liquid app tests",)),
                            ("macos-liquid", ("Run the platform-dependent Liquid app tests", "Build the Liquid macOS app"))):
            names = list(all_steps(workflow)[job])
            for step in ("Restore Rust build", "Save Rust build"):
                self.assertEqual((ROOT / "liquid/app" / target).resolve(), ROOT / field(step_lines(workflow, step, job), "path"))
            for build in builds:
                self.assertLess(names.index("Restore Rust build"), names.index(build))
                self.assertLess(names.index(build), names.index("Save Rust build"))

    def test_native_cache_archives_build_outputs_but_never_sources_or_packages(self) -> None:
        workflow = workflow_text()
        native = step_lines(workflow, "Restore native builds")
        self.assertTrue(field(native, "key").startswith(field(native, "restore-keys")))
        self.assertTrue(field(native, "key").startswith("native-v3-"))
        for job, before, step, after in (("liquid", "Restore native builds", "Remove restored native sources", None),
                                         ("macos-liquid", "Restore native builds", "Remove restored native sources", None),
                                         ("liquid", None, "Remove native sources before saving", "Save native builds")):
            names = list(all_steps(workflow)[job])
            self.assertEqual(names[names.index(step) - 1] if before else names[names.index(step) + 1], before or after)
        self.assertEqual(field(step_lines(workflow, "Remove native sources before saving"), "if"),
                         field(step_lines(workflow, "Save native builds"), "if"))
        self.assertEqual(step_run(workflow, "Remove native sources before saving"), "*drop-sources-run")
        drop = step_run(workflow, "Remove restored native sources").removeprefix("&drop-sources-run ")
        paths = [line.strip() for line in native[native.index("          path: &native-paths |") + 1:] if line.startswith("            ")]
        build = "liquid/app/.dart_tool/hooks_runner/shared/libghostty/build/"
        sources = [".cache/zig/p/ghostty-1-hash/build.zig", ".pub-cache/hosted/pub.dev/libghostty-0.0.13/hook/build.dart",
                   build + "ghostty-source-e3ac62001ef2/src/input.zig", build + "ghostty-source-e3ac62001ef2/zig-pkg/x/build.zig",
                   build + "ghostty-git-e3ac62001ef2/src/input.zig", build + "e3ac62001ef2.tar.gz"]
        outputs = [".cache/zig/o/hash/libghostty-vt.a", ".cache/zig/h/hash.txt",
                   "liquid/app/.dart_tool/hooks_runner/liquid/hash/output.json",
                   "liquid/app/.dart_tool/hooks_runner/libghostty/hash/lib/libghostty.dylib"]
        with tempfile.TemporaryDirectory() as temporary:
            home = Path(temporary).resolve()
            for name in sources + outputs:
                (home / name).parent.mkdir(parents=True, exist_ok=True)
                (home / name).write_text("input\n")
            subprocess.run(["bash", "-ec", drop], cwd=home, env={**os.environ, "HOME": str(home)}, check=True)
            archived = set()
            for path in paths:
                self.assertFalse(path.startswith("!"), "actions/cache archives negated paths anyway")
                archived |= {str(file.relative_to(home)) for file in (home / path.removeprefix("~/")).rglob("*") if file.is_file()}
            self.assertEqual(archived, set(outputs))

    def test_rust_caches_drop_what_the_next_run_cleans_after_the_coverage_is_judged_or_kept(self) -> None:
        workflow, name = workflow_text(), "Remove workspace builds before saving"
        self.assertEqual({job: list(steps)[list(steps).index(name) - 1:] for job, steps in all_steps(workflow).items() if name in steps},
                         {"test": ["Keep the shard's Rust coverage", name, "Save Rust build"],
                          "macos-rust": ["Check Rust coverage on macOS", name, "Save Rust build"]})
        self.assertEqual(field(step_lines(workflow, name), "if"), field(step_lines(workflow, "Save Rust build"), "if"))
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary).resolve()
            for path, body in (("bin/cargo", STUB_CARGO), ("target/shards/1-of-3.profraw", "kept\n"), ("target/debug/deps/tests-1", "object\n"),
                               ("target/CACHEDIR.TAG", "Signature: 8a477f597d28d172789f06886806bc55\n"), ("target/tmp/other", "other\n")):
                (root / path).parent.mkdir(parents=True, exist_ok=True)
                (root / path).write_text(body)
            (root / "bin/cargo").chmod(0o755)

            def trim(fail: str) -> int:
                return subprocess.run(["bash", "-eo", "pipefail", "-c", step_run(workflow, name)], cwd=root, env={
                    **os.environ, "PATH": f"{root / 'bin'}:{os.environ['PATH']}", "STUB_LOG": str(root / "log"), "STUB_FAIL": fail}).returncode

            self.assertNotEqual(trim("clean"), 0)
            (root / "log").write_text("")
            self.assertEqual(trim(""), 0)
            self.assertEqual((root / "log").read_text().splitlines(), ["|llvm-cov show-env --sh", "1|llvm-cov clean --workspace"])
            self.assertEqual({str(file.relative_to(root / "target")) for file in (root / "target").rglob("*") if file.is_file()},
                             {"CACHEDIR.TAG", "tmp/other"})

    def test_cached_or_stale_toolchains_never_skip_their_checksums(self) -> None:
        workflow = workflow_text()
        for step, stale in (("Install pinned Flutter", "flutter/bin/flutter"), ("Install pinned Zig and Ghostty source", "zig/zig")):
            with self.subTest(step=step), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                for name, body in ((stale, "#!/bin/sh\necho 0.16.0\n"), ("bin/curl", '#!/bin/sh\nwhile [ "$1" != -o ]; do shift; done\necho bogus > "$2"\n')):
                    (root / name).parent.mkdir(parents=True, exist_ok=True)
                    (root / name).write_text(body)
                    (root / name).chmod(0o755)
                (root / "flutter").mkdir(exist_ok=True)
                (root / "flutter/version").write_text(re.search(r"\n  flutter: (\S+)", (ROOT / "liquid/app/pubspec.yaml").read_text())[1])
                env = dict(re.findall(r"^          ([A-Z0-9_]+): (\S+)$", "\n".join(step_lines(workflow, step)), re.M))
                env |= {"PATH": f"{root / 'bin'}:{os.environ['PATH']}", "RUNNER_TEMP": str(root), "RUNNER_OS": "Linux",
                        "RUNNER_ARCH": "X64", "GITHUB_PATH": str(root / "path"), "ZIG_VERSION": "0.16.0", "GHOSTTY_COMMIT": "0" * 40}
                result = subprocess.run(["bash", "-e", "-c", step_run(workflow, step)], cwd=ROOT, env=env, capture_output=True)
                self.assertNotEqual(result.returncode, 0)
                self.assertFalse((root / "path").exists())

    def test_gate_commands_run_full_suites_and_fail_with_their_tools(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary).resolve()
            for script in ("gate.mjs", "ci-product-scope.mjs", "ci-main.mjs", "check-dart-coverage.mjs", "merge-dart-coverage.mjs"):
                (root / "scripts").mkdir(exist_ok=True)
                shutil.copy(ROOT / "scripts" / script, root / "scripts" / script)
            (root / "liquid/app").mkdir(parents=True)
            for name, body in (("cargo", STUB_CARGO), ("flutter", STUB_FLUTTER), ("rustc", STUB_RUSTC), ("zstd", STUB_ZSTD),
                               ("sysroot/lib/rustlib/host/bin/llvm-profdata", STUB_PROFDATA)):
                (root / "bin" / name).parent.mkdir(parents=True, exist_ok=True)
                (root / "bin" / name).write_text(body)
                (root / "bin" / name).chmod(0o755)
            subprocess.run(["git", "init", "-q", str(root)], check=True)
            (root / ".git/info/exclude").write_text("coverage/\ntarget/\n")
            log = root / ".git/stub.log"

            def commit(*names: str) -> None:
                for name in names:
                    (root / name).parent.mkdir(parents=True, exist_ok=True)
                    with (root / name).open("a") as file:
                        file.write("change\n")
                subprocess.run(["git", "-C", str(root), "add", "--all"], check=True)
                subprocess.run(["git", "-C", str(root), "-c", "user.name=Gate", "-c", "user.email=gate@example.invalid", "commit",
                                "-q", "--allow-empty", "-m", "Gate"], check=True)

            commit()
            packages = [{"name": name, "version": "0.0.0", "manifest_path": str(root / folder / name / "Cargo.toml"), "dependencies": []}
                        for folder, name in (("meta-harness", "meta-harness-core"), ("liquid", "liquid_bridge"))]

            def gate(suite: str, **env: str) -> tuple[int, list[str]]:
                log.write_text("")
                result = subprocess.run(["node", str(root / "scripts/gate.mjs"), "--ci", suite], capture_output=True,
                                        env={**os.environ, "PATH": f"{root / 'bin'}:{os.environ['PATH']}", "STUB_LOG": str(log),
                                             "STUB_METADATA": json.dumps({"packages": packages}), "GATE_BASE": "HEAD",
                                             "COVERAGE_EXCLUSIONS": EXCLUSIONS, "STUB_FAIL": "", "STUB_HITS": "1 1",
                                             "STUB_SKIPPED": "", "STUB_ABSENT": "", **env})
                return result.returncode, [line for line in log.read_text().splitlines() if "|metadata" not in line]

            runner = 'target."cfg(all())".runner = ' + json.dumps(["node", str(root / "scripts/run-isolated-rust-test.mjs")]).replace(", ", ",")
            nextest = f"nextest run --no-fail-fast --config {runner} --locked --all-targets"
            self.assertEqual(gate("coverage"), (0, [
                "|llvm-cov show-env --sh", "1|llvm-cov clean --workspace",
                f"1|{nextest} --workspace --all-features",
                f"1|llvm-cov report --failure-mode all --fail-under-lines 85 --ignore-filename-regex {EXCLUSIONS} --show-missing-lines"]))
            worker = "|build --locked --workspace --all-features --bin liquid-app-worker"
            liq = "|build --locked -p liquid-cli"
            self.assertEqual(gate("windows"), (0, [liq, f"|{nextest} -p meta-harness-core@0.0.0"]))
            self.assertEqual(gate("rust"), (0, [worker, f"|{nextest} -p meta-harness-core@0.0.0 -p liquid_bridge@0.0.0 --all-features"]))
            runtime = {"name": "liquid-app-runtime", "version": "0.0.0", "manifest_path": str(root / "liquid/liquid-app-runtime/Cargo.toml"), "dependencies": []}
            self.assertEqual(gate("rust", STUB_METADATA=json.dumps({"packages": [*packages, runtime]})),
                             (0, [f"|{nextest} -p meta-harness-core@0.0.0 -p liquid_bridge@0.0.0 -p liquid-app-runtime@0.0.0 --all-features"]))
            for suite in ("coverage", "windows", "rust"):
                self.assertNotEqual(gate(suite, STUB_FAIL="nextest")[0], 0)
            shards = root / "target/shards"
            kept = {}
            for index in "12":
                shutil.rmtree(root / "target", ignore_errors=True)
                (root / "target/debug/deps").mkdir(parents=True)
                (root / "target/debug/deps/restored-1").touch(mode=0o755)
                self.assertEqual(gate("rust-shard", SHARD=f"{index}/2"), (0, [
                    "|llvm-cov show-env --sh", "1|llvm-cov clean --workspace",
                    f"1|{nextest} --workspace --all-features --partition slice:{index}/2"]))
                kept |= {path.name: path.read_bytes() for path in shards.iterdir()}
            self.assertEqual(set(kept), {"objects.tar.zst", "1-of-2.profraw", "2-of-2.profraw"})
            with tarfile.open(shards / "objects.tar.zst") as objects:
                self.assertIn("target/debug/deps/tests-1", objects.getnames())
                self.assertNotIn("target/debug/deps/restored-1", objects.getnames())

            def rust_coverage(*missing: str, **env: str) -> tuple[int, list[str]]:
                shutil.rmtree(root / "target")
                shards.mkdir(parents=True)
                for name in kept.keys() - missing:
                    (shards / name).write_bytes(kept[name])
                return gate("rust-coverage", **env)

            self.assertEqual(rust_coverage(), (0, [
                "|llvm-cov show-env --sh", f"1|llvm-cov report --failure-mode all --fail-under-lines 85 --ignore-filename-regex {EXCLUSIONS} --show-missing-lines",
                "object", "1/2", "2/2"]))
            for name in kept:
                self.assertNotEqual(rust_coverage(name)[0], 0)
            self.assertNotEqual(rust_coverage(STUB_FAIL="report")[0], 0)
            for shard in ("", "0/2", "3/2", "1", "1/2/3"):
                for suite in ("rust-shard", "dart-shard"):
                    self.assertEqual(gate(suite, SHARD=shard)[1], [])
                    self.assertNotEqual(gate(suite, SHARD=shard)[0], 0)

            commit("liquid/app/test/a_test.dart", "liquid/app/test/b/b_test.dart", "liquid/app/test/core_workspace_test.dart", "liquid/app/test/fixture.dart")
            reports = root / "liquid/app/coverage/shards"

            def dart_shards(first: str, second: str) -> list[str]:
                shutil.rmtree(reports, ignore_errors=True)
                runs = [gate("dart-shard", SHARD=f"{index}/2", STUB_HITS=hits) for index, hits in ((1, first), (2, second))]
                self.assertEqual([code for code, _ in runs], [0, 0])
                return [line for _, log in runs for line in log]

            flutter = f"test --concurrency=3 --file-reporter json:{root / 'liquid/app/coverage/report.json'}"
            ran = dart_shards("0 2", "3 0")
            self.assertEqual(ran[::2], [worker, worker])
            self.assertTrue(all(line.startswith(f"|{flutter} --coverage test/") for line in ran[1::2]))
            self.assertEqual(sorted(word for line in ran for word in line.split() if "test/" in word),
                             ["test/a_test.dart", "test/b/b_test.dart", "test/core_workspace_test.dart"])
            self.assertEqual(gate("dart-coverage")[0], 0)
            self.assertEqual((root / "liquid/app/coverage/lcov.info").read_text(),
                             "SF:lib/a.dart\nDA:1,3\nDA:2,2\nLF:2\nLH:2\nend_of_record\n")
            dart_shards("1 0", "1 0")
            self.assertNotEqual(gate("dart-coverage")[0], 0)
            for name in ("1-of-2", "2-of-2", "1-of-2/lcov.info", "2-of-2/tests.json"):
                dart_shards("1 1", "1 1")
                self.assertEqual(gate("dart-coverage")[0], 0)
                shutil.rmtree(reports / name) if (reports / name).is_dir() else (reports / name).unlink()
                self.assertNotEqual(gate("dart-coverage")[0], 0)
            dart_shards("1 1", "1 1")
            with (reports / "1-of-2/lcov.info").open("a") as shard:
                shard.write("SF:\nDA:1,1\nend_of_record\n")
            self.assertNotEqual(gate("dart-coverage")[0], 0)
            dart_shards("1 1", "1 1")
            commit("liquid/app/test/d_test.dart")
            self.assertNotEqual(gate("dart-coverage")[0], 0)
            self.assertNotEqual(gate("dart-shard", SHARD="9/9")[0], 0)
            (root / "liquid/app/test/e_test.dart").write_text("skip: !Platform.isMacOS\n")
            (root / "liquid/app/test/fixture.dart").write_text("Platform.isMacOS; Directory.systemTemp;\n")
            (root / "liquid/app/test/a_test.dart").write_text("import 'fixture.dart';\n")
            commit()
            both = f"|{flutter} test/core_workspace_test.dart test/e_test.dart"
            self.assertEqual(gate("flutter-platform"), (0, [worker, both]))
            for hidden in ("STUB_SKIPPED", "STUB_ABSENT"):
                self.assertEqual(gate("dart-shard", SHARD="1/1", **{hidden: "test/e_test.dart"})[0], 0)
                self.assertNotEqual(gate("dart-shard", SHARD="1/1", **{hidden: "test/a_test.dart"})[0], 0)
                self.assertNotEqual(gate("flutter-platform", **{hidden: "test/e_test.dart"})[0], 0)
            commit("liquid/app/test/a_test.dart", "liquid/app/test/e_test.dart")
            self.assertEqual(gate("flutter-platform", GATE_BASE="HEAD~1"), (0, [worker, f"|{flutter} test/e_test.dart"]))
            commit("liquid/app/test/a_test.dart")
            self.assertEqual(gate("flutter-platform", GATE_BASE="HEAD~1"), (0, [worker, both]))
            commit("liquid/app/test/a_test.dart", "scripts/check-new.mjs")
            self.assertEqual(gate("flutter-platform", GATE_BASE="HEAD~1"), (0, [worker, both]))
            self.assertEqual(gate("windows", GATE_BASE="HEAD~1"), (0, [liq, f"|{nextest} -p meta-harness-core@0.0.0"]))
            commit("liquid/app/test/css_glass_test.dart")
            drawn = "test/css_glass_test.dart"
            self.assertEqual(gate("flutter-platform"), (0, [
                worker, f"|{flutter} test/core_workspace_test.dart {drawn} test/e_test.dart",
                worker, f"|{flutter} --enable-impeller {drawn}"]))
            self.assertEqual(gate("dart-shard", SHARD="1/1", STUB_SKIPPED=drawn)[0], 0)
            self.assertNotEqual(gate("flutter-platform", STUB_SKIPPED=drawn)[0], 0)
            (root / "liquid/app/test/core_workspace_test.dart").unlink()
            self.assertNotEqual(gate("flutter-platform")[0], 0)

    def test_runs_cover_main_pull_requests_and_requests_and_supersede_stale_ones(self) -> None:
        workflow = workflow_text()
        self.assertIn("on:\n  workflow_dispatch:\n  pull_request:\n    branches: [main]\n", workflow)
        self.assertIn("  push:\n    branches:\n      - main\n\n", workflow)
        self.assertIn("  group: ci-${{ github.event_name }}-${{ github.ref == 'refs/heads/main'"
                      " && github.sha || github.ref }}\n  cancel-in-progress: true\n", workflow)


if __name__ == "__main__":
    unittest.main()
