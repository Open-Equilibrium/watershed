import itertools
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import tomllib
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
CACHE = "55cc8345863c7cc4c66a329aec7e433d2d1c52a9"
ACTION_PINS = {
    "actions/checkout": "3d3c42e5aac5ba805825da76410c181273ba90b1",
    "actions/setup-node": "8fccf151e3ba8038c300f83b40c8fd1e94f9c5ce",
    "actions/cache/restore": CACHE,
    "actions/cache/save": CACHE,
    "taiki-e/install-action": "501bf3595e5fdb7b77ce4ef5d2296dfecfe6602c",
}
UBUNTU, MAC = "matrix.os == 'ubuntu-24.04'", "matrix.os == 'xcode-27'"
RUST = "needs.scope.outputs.rust == 'true'"
EXCLUSIONS = (r"((^|[\\/])(tests?|src[\\/]tests\.rs)([\\/]|$)|liquid[\\/]liquid-bridge[\\/]src[\\/]frb_generated\.rs$"
              r"|meta-harness[\\/]meta-harness-cli[\\/]src[\\/]main\.rs$)")
STUB_CARGO = """#!/bin/sh
printf '%s|%s\\n' "${SHOW_ENV:-}" "$*" >> "$STUB_LOG"
case "$*" in
  "llvm-cov show-env --sh") echo "export SHOW_ENV=1" ;;
  metadata*) echo "$STUB_METADATA" ;;
  *"$STUB_FAIL"*) [ -n "$STUB_FAIL" ] && exit 1 ;;
esac
exit 0
"""
STUB_FLUTTER = """#!/bin/sh
printf '|%s\\n' "$*" >> "$STUB_LOG"
mkdir -p coverage
printf 'SF:lib/a.dart\\nLF:100\\nLH:%s\\nend_of_record\\n' "$STUB_HIT" > coverage/lcov.info
"""
GATES = {
    "Check lints": ("test", None, "cargo clippy --locked --workspace --all-targets --all-features -- -D warnings"),
    "Check formatting": ("checks", RUST, "cargo fmt --all --check"),
    "Check RustSec advisories": ("checks", RUST, "cargo audit"),
    "Check dependency policy": ("checks", RUST, "cargo deny check"),
    "Check Node advisories": ("checks", "needs.scope.outputs.product == 'true'", "pnpm audit"),
    "Render HTML docs": ("checks", None, "node scripts/check-html-render.mjs"),
    "Run repository tooling tests": ("checks", None, "node scripts/gate.mjs --ci python"),
    "Check Rust coverage": ("test", None, "node scripts/gate.mjs --ci coverage"),
    "Run Meta-Harness tests on Windows": ("windows", None, "node scripts/gate.mjs --ci windows"),
    "Analyze the Liquid app": ("liquid", UBUNTU, "flutter analyze"),
    "Test the Liquid app": ("liquid", MAC, "node scripts/gate.mjs --ci flutter"),
    "Check the Liquid app coverage": ("liquid", UBUNTU, "node scripts/gate.mjs --ci dart-coverage"),
    "Check the Liquid key helper": ("macos-app", None, "sh liquid/app/macos/LiquidKey/test.sh"),
    "Build the Liquid macOS app": ("macos-app", None, "flutter build macos --debug"),
    "Run the Liquid macOS app tests": ("macos-app", None,
                                       "xcodebuild test -workspace macos/Runner.xcworkspace -scheme Runner -destination 'platform=macOS'"),
}


def workflow_text() -> str:
    return (ROOT / ".github" / "workflows" / "ci.yml").read_text(encoding="utf-8")


def jobs(workflow: str) -> dict[str, list[str]]:
    result: dict[str, list[str]] = {}
    for line in workflow.split("\njobs:\n", 1)[1].splitlines():
        if re.fullmatch(r"  [\w-]+:", line):
            result[line.strip(" :")] = []
        else:
            result[list(result)[-1]].append(line)
    return result


def all_steps(workflow: str) -> dict[str, dict[str, list[str]]]:
    anchors, result = {}, {}
    for job, lines in jobs(workflow).items():
        steps = []
        for line in lines[lines.index("    steps:") + 1:]:
            if line.startswith("      - "):
                steps.append([line])
            elif steps:
                steps[-1].append(line)
        result[job] = {}
        for step in steps:
            head = step[0][8:]
            if head.startswith("&"):
                step = anchors[head[1:]] = [f"      - {step[1].strip()}", *step[2:]]
            elif head.startswith("*"):
                step = anchors[head[1:]]
            result[job][step[0].removeprefix("      - name: ")] = step
    return result


def step_lines(workflow: str, name: str, job: str | None = None) -> list[str]:
    return next(steps[name] for other, steps in all_steps(workflow).items() if job in (None, other) and name in steps)


def field(lines: list[str], key: str) -> str | None:
    return next((line.split(": ", 1)[1] for line in lines if re.match(rf"\s+(- )?{key}: ", line)), None)


def step_run(workflow: str, name: str, job: str | None = None) -> str:
    lines = step_lines(workflow, name, job)
    start = next(index for index, line in enumerate(lines) if line.startswith("        run:"))
    style = lines[start][13:].strip()
    if style not in ("|", ">-"):
        return style
    body = list(itertools.takewhile(lambda line: line.startswith("          ") or not line.strip(), lines[start + 1:]))
    body = [line[10:] for line in body]
    return (" " if style == ">-" else "\n").join(body).strip()


class CiWorkflowContractTest(unittest.TestCase):
    def test_gates_run_their_commands_where_selected(self) -> None:
        workflow = workflow_text()
        steps = all_steps(workflow)
        self.assertEqual([job for job, lines in jobs(workflow).items() if "    continue-on-error: true" in lines],
                         ["links", "runtime"])
        self.assertEqual(workflow.count("continue-on-error"), 2)
        for job, host in (("test", "${{ matrix.os }}"), ("liquid", "${{ matrix.os }}"), ("macos-app", "xcode-27"),
                          ("installer", "xcode-27"), ("windows", "windows-2025")):
            self.assertIn(f"    runs-on: {host}", jobs(workflow)[job])
            if host.startswith("$"):
                self.assertIn('        os: ${{ fromJSON(github.event_name == \'workflow_dispatch\' && \'["ubuntu-24.04"]\' || \'["ubuntu-24.04", "xcode-27"]\') }}', jobs(workflow)[job])
        for name, (job, condition, command) in GATES.items():
            with self.subTest(step=name):
                self.assertEqual([other for other in steps if name in steps[other]], [job])
                self.assertEqual(field(steps[job][name], "if"), condition)
                self.assertEqual(step_run(workflow, name, job), command)
        self.assertIn("lychee --no-progress --offline --include-fragments -- @docs",
                      step_run(workflow, "Check documentation links", "checks"))
        app = list(steps["macos-app"])
        self.assertLess(app.index("Build the Liquid macOS app"), app.index("Run the Liquid macOS app tests"))
        self.assertIn(f"  COVERAGE_EXCLUSIONS: '{EXCLUSIONS}'\n", workflow)

    def test_actions_downloads_and_versions_are_pinned_to_their_sources(self) -> None:
        workflow = workflow_text()
        uses = re.findall(r"uses: ([^@\s]+)@(\S+)", workflow)
        self.assertEqual({action for action, _ in uses}, set(ACTION_PINS))
        for action, sha in uses:
            self.assertEqual(sha, ACTION_PINS[action], action)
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
        for path in ("rust-toolchain.toml", "liquid/liquid-bridge/rust-toolchain.toml"):
            with (ROOT / path).open("rb") as file:
                toolchains.append({k: v for k, v in tomllib.load(file)["toolchain"].items() if k != "targets"})
        self.assertEqual(toolchains[0], toolchains[1])
        self.assertNotIn(toolchains[0]["channel"], workflow)

    def test_caches_are_keyed_by_their_inputs_and_written_only_by_main(self) -> None:
        workflow = workflow_text()
        scope = step_lines(workflow, "Classify changes")
        self.assertIn("github.event_name == 'push'", field(scope, "GH_TOKEN"))
        for job in ("liquid", "macos-app"):
            steps = list(all_steps(workflow)[job])
            self.assertLess(steps.index("Restore Rust build"), steps.index("Install pinned Zig and Ghostty source"))
        for restore, save, inputs in (
            ("Restore Rust build", "Save Rust build", ("rust-toolchain.toml", "**/Cargo.lock")),
            ("Restore native builds", "Save native builds",
             ("env.ZIG_VERSION", "env.GHOSTTY_COMMIT", "liquid/app/pubspec.yaml", "liquid/app/pubspec.lock")),
        ):
            with self.subTest(cache=restore):
                key, id_ = (field(step_lines(workflow, restore), name) for name in ("key", "id"))
                self.assertTrue(all(value in key for value in inputs), key)
                self.assertTrue(key.endswith(field(scope, "RUST_HASH" if id_ == "target" else "NATIVE_HASH")))
                self.assertEqual(field(step_lines(workflow, save), "if"),
                                 f"github.ref == 'refs/heads/main' && steps.{id_}.outputs.cache-hit != 'true'")
                self.assertEqual(field(step_lines(workflow, save), "key"), f"${{{{ steps.{id_}.outputs.cache-primary-key }}}}")

    def test_jobs_that_compile_the_bridge_restore_and_save_the_folder_its_hook_builds_into(self) -> None:
        workflow = workflow_text()
        hook = (ROOT / "liquid/app/hook/build.dart").read_text(encoding="utf-8")
        target = re.search(r"'CARGO_TARGET_DIR': input\.packageRoot\s*\.resolve\('([^']+)'\)", hook)[1]
        for job, builds in (("liquid", ("Test the Liquid app", "Check the Liquid app coverage")), ("macos-app", ("Build the Liquid macOS app",))):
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
                                         ("macos-app", "Restore native builds", "Remove restored native sources", None),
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
            for script in ("gate.mjs", "ci-product-scope.mjs", "check-dart-coverage.mjs"):
                (root / "scripts").mkdir(exist_ok=True)
                shutil.copy(ROOT / "scripts" / script, root / "scripts" / script)
            (root / "liquid/app").mkdir(parents=True)
            for name, body in (("cargo", STUB_CARGO), ("flutter", STUB_FLUTTER)):
                (root / "bin").mkdir(exist_ok=True)
                (root / "bin" / name).write_text(body)
                (root / "bin" / name).chmod(0o755)
            subprocess.run(["git", "init", "-q", str(root)], check=True)
            (root / ".git/info/exclude").write_text("coverage/\n")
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
            packages = [{"name": name, "manifest_path": str(root / folder / name / "Cargo.toml"), "dependencies": []}
                        for folder, name in (("meta-harness", "meta-harness-core"), ("liquid", "liquid_bridge"))]

            def gate(suite: str, **env: str) -> tuple[int, list[str]]:
                log.write_text("")
                result = subprocess.run(["node", str(root / "scripts/gate.mjs"), "--ci", suite], capture_output=True,
                                        env={**os.environ, "PATH": f"{root / 'bin'}:{os.environ['PATH']}", "STUB_LOG": str(log),
                                             "STUB_METADATA": json.dumps({"packages": packages}), "GATE_BASE": "HEAD",
                                             "COVERAGE_EXCLUSIONS": EXCLUSIONS, "STUB_FAIL": "", "STUB_HIT": "90", **env})
                return result.returncode, [line for line in log.read_text().splitlines() if "|metadata" not in line]

            runner = 'target."cfg(all())".runner = ' + json.dumps(["node", str(root / "scripts/run-isolated-rust-test.mjs")]).replace(", ", ",")
            nextest = f"nextest run --no-fail-fast --config {runner} --locked --all-targets"
            self.assertEqual(gate("coverage"), (0, [
                "|llvm-cov show-env --sh", "1|llvm-cov clean --workspace",
                "1|build -p liquid-app-runtime --features worker,unconfined-for-tests --locked",
                f"1|{nextest} --workspace --all-features",
                f"1|llvm-cov report --fail-under-lines 85 --ignore-filename-regex {EXCLUSIONS} --show-missing-lines"]))
            self.assertEqual(gate("windows"), (0, [f"|{nextest} -p meta-harness-core"]))
            worker = "|build --locked -p liquid-app-runtime --features worker,unconfined-for-tests"
            impeller = ["|test --enable-impeller test/css_conformance_paint_test.dart test/css_conformance_replaced_test.dart"
                        " test/css_glass_test.dart"] if sys.platform == "darwin" else []
            self.assertEqual(gate("flutter"), (0, [worker, "|test --concurrency=3 test", *impeller]))
            self.assertEqual(gate("dart-coverage"), (0, [worker, "|test --concurrency=3 --coverage"]))
            self.assertNotEqual(gate("dart-coverage", STUB_HIT="84")[0], 0)
            for suite in ("coverage", "windows"):
                self.assertNotEqual(gate(suite, STUB_FAIL="nextest")[0], 0)
            commit("liquid/app/test/a_test.dart")
            self.assertEqual(gate("flutter", GATE_BASE="HEAD~1"), (0, [worker, "|test --concurrency=3 test/a_test.dart"]))
            commit("liquid/app/test/a_test.dart", "scripts/check-new.mjs")
            self.assertEqual(gate("flutter", GATE_BASE="HEAD~1"), (0, [worker, "|test --concurrency=3 test", *impeller]))
            self.assertEqual(gate("windows", GATE_BASE="HEAD~1"), (0, [f"|{nextest} -p meta-harness-core"]))

    def test_runs_cover_main_pull_requests_and_requests_and_supersede_stale_ones(self) -> None:
        workflow = workflow_text()
        self.assertIn("on:\n  workflow_dispatch:\n  pull_request:\n    branches: [main]\n", workflow)
        self.assertIn("  push:\n    branches:\n      - main\n\n", workflow)
        self.assertIn("  group: ci-${{ github.event_name }}-${{ github.ref == 'refs/heads/main'"
                      " && github.sha || github.ref }}\n  cancel-in-progress: true\n", workflow)


if __name__ == "__main__":
    unittest.main()
