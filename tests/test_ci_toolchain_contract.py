import itertools
import json
import os
import re
import shlex
import shutil
import subprocess
import sys
import tempfile
import tomllib
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
WORKFLOW_PATH = ROOT / ".github" / "workflows" / "ci.yml"
PACKAGE = json.loads((ROOT / "package.json").read_text(encoding="utf-8"))
NODE_VERSION = (ROOT / ".node-version").read_text(encoding="utf-8").strip()
TEST_ISOLATION = (
    'target."cfg(all())".runner = ["node", "../../scripts/run-isolated-rust-test.mjs"]'
)
ACTION_PINS = {
    "actions/checkout": "3d3c42e5aac5ba805825da76410c181273ba90b1",
    "actions/setup-node": "8fccf151e3ba8038c300f83b40c8fd1e94f9c5ce",
    "actions/upload-artifact": "cf430e030ddbb5b0abf93d22962f4752f3646cd9",
    "taiki-e/install-action": "b581dad4aab2de49d9f6c9a8dfadeeef765c8960",
}
UBUNTU = "matrix.os == 'ubuntu-24.04'"
MAC = "matrix.os == 'xcode-27'"
PRODUCT = "needs.scope.outputs.product == 'true'"
LIQUID = "needs.scope.outputs.liquid == 'true'"
LIQUID_COVERAGE_PACKAGES = "-p meta-harness-cli -p meta-harness-core -p liquid_bridge -p liquid-core -p liquid-storage -p liquid-app-runtime -p liquid-cli -p liquid-channel"
MATRIX_JOBS = ("checks", "test", "flow-agent", "flow-coverage", "liquid")
M12_EXECUTOR = "target/m12-standard/release/flow-executor"
EVIDENCE_ONLY_UNIX_RUNNER_PATTERN = (
    r"flow-agent[\\/]flow-agent-core[\\/]src[\\/]runtime[\\/]"
    r"tool_runner[\\/]unix_process(\.rs|[\\/])"
)
M12_INSTALLER_ACCEPTANCE = ROOT / "scripts" / "run-m12-installer-acceptance.sh"
M12_READINESS_NEGATIVES = ROOT / "scripts" / "run-m12-readiness-negatives.sh"


def workflow_text() -> str:
    return WORKFLOW_PATH.read_text(encoding="utf-8")


def field_block(lines: list[str], indent: str) -> list[str]:
    return list(itertools.takewhile(lambda line: not line.strip() or line.startswith(indent), lines))


def ci_push_branches(workflow: str) -> tuple[str, ...]:
    lines = workflow.splitlines()
    try:
        push_start = lines.index("  push:")
    except ValueError:
        raise AssertionError("CI push.branches must use the canonical block form")
    push_end = next(
        (
            index
            for index in range(push_start + 1, len(lines))
            if lines[index] and not lines[index].startswith("    ")
        ),
        len(lines),
    )
    try:
        branches_start = lines.index("    branches:", push_start + 1, push_end)
    except ValueError:
        raise AssertionError("CI push.branches must use the canonical block form")
    branches = []
    for line in field_block(lines[branches_start + 1 : push_end], "      "):
        item = line.strip()
        if item.startswith("- ") and not item.startswith("- #"):
            branches.append(item[2:].strip().strip('"'))
    return tuple(branches)


def jobs(workflow: str) -> dict[str, list[str]]:
    lines = workflow.splitlines()
    result: dict[str, list[str]] = {}
    current = None
    for line in lines[lines.index("jobs:") + 1:]:
        if line and not line.startswith(" "):
            break
        match = re.fullmatch(r"  ([A-Za-z0-9_-]+):", line)
        if match:
            current = result.setdefault(match.group(1), [])
        elif current is not None:
            current.append(line)
    return result


def job_steps(workflow: str, job: str) -> dict[str, list[str]]:
    anchors: dict[str, list[str]] = {}
    parsed: dict[str, list[list[str]]] = {}
    for name, lines in jobs(workflow).items():
        body = lines[lines.index("    steps:") + 1:] if "    steps:" in lines else []
        body = field_block(body, "      ")
        steps: list[list[str]] = []
        for line in body:
            if line.startswith("      - "):
                steps.append([line])
            elif steps:
                steps[-1].append(line)
        resolved = []
        for step in steps:
            head = step[0].removeprefix("      - ")
            if head.startswith("&"):
                step = [f"      - {step[1].strip()}", *step[2:]]
                anchors[head[1:]] = step
            elif head.startswith("*"):
                step = anchors[head[1:]]
            resolved.append(step)
        parsed[name] = resolved
    if job not in parsed:
        raise AssertionError(f"missing CI job: {job}")
    result: dict[str, list[str]] = {}
    for step in parsed[job]:
        name = step[0].removeprefix("      - name: ")
        if name in result:
            raise AssertionError(f"duplicate CI step in {job}: {name}")
        result[name] = step
    return result


def step_lines(workflow: str, name: str, job: str | None = None) -> list[str]:
    if job is not None:
        steps = job_steps(workflow, job)
        if name not in steps:
            raise AssertionError(f"missing CI step in {job}: {name}")
        return steps[name]
    copies = {
        tuple(steps[name])
        for steps in (job_steps(workflow, other) for other in jobs(workflow))
        if name in steps
    }
    if not copies:
        raise AssertionError(f"missing CI step: {name}")
    if len(copies) > 1:
        raise AssertionError(f"CI step differs between jobs: {name}")
    return list(copies.pop())


def job_of(workflow: str, name: str) -> list[str]:
    return [job for job in jobs(workflow) if name in job_steps(workflow, job)]


def step_run(workflow: str, name: str) -> str:
    lines = step_lines(workflow, name)
    run_index = next(
        (index for index, line in enumerate(lines) if line.startswith("        run:")),
        None,
    )
    if run_index is None:
        raise AssertionError(f"CI step has no command: {name}")
    declaration = lines[run_index].removeprefix("        run:").strip()
    if declaration not in ("|", ">-"):
        return declaration
    block = field_block(lines[run_index + 1 :], "          ")
    if declaration == ">-":
        while block and not block[-1].strip():
            block.pop()
        if not all(re.match(r"          \S", line) for line in block):
            raise AssertionError(f"unsupported folded CI command: {name}")
        return " ".join(line.removeprefix("          ") for line in block)
    body = [line.removeprefix("          ") if line.startswith("          ") else "" for line in block]
    return "\n".join(body).rstrip()


def folded_tokens(workflow: str, name: str) -> list[str]:
    command = step_run(workflow, name)
    return shlex.split(" ".join(command.splitlines()))


def assert_step_state(
    case: unittest.TestCase,
    workflow: str,
    name: str,
    *,
    job: str,
    condition: str | None = None,
    continue_on_error: bool = False,
) -> list[str]:
    case.assertEqual(job_of(workflow, name), [job], name)
    lines = step_lines(workflow, name, job)
    case.assertEqual(
        [line.removeprefix("        if: ") for line in lines if line.startswith("        if:")],
        [] if condition is None else [condition],
    )
    case.assertEqual(
        [line for line in lines if line.startswith("        continue-on-error:")],
        ["        continue-on-error: true"] if continue_on_error else [],
    )
    return lines


def step_names(workflow: str, job: str) -> list[str]:
    return list(job_steps(workflow, job))


class CiWorkflowContractTest(unittest.TestCase):
    def test_native_platform_gates_select_the_owned_packages(self) -> None:
        workflow = workflow_text()
        matrices = re.findall(r"^        os: \[([^\n]+)\]$", workflow, re.MULTILINE)
        self.assertEqual(
            {tuple(host.strip() for host in matrix.split(",")) for matrix in matrices},
            {("ubuntu-24.04", "xcode-27")},
        )
        self.assertIn("    runs-on: ubuntu-24.04", jobs(workflow)["m11-evidence"])
        assert_step_state(self, workflow, "Run native release Executor acceptance", job="flow-agent")
        assert_step_state(self, workflow, "Run privileged M1.2 installer acceptance", job="flow-agent")
        privileged = step_run(workflow, "Run privileged M1.2 installer acceptance")
        self.assertIn('sudo -n -- /usr/bin/env PATH="$PATH" SUDO_USER="$(id -un)"', privileged)
        self.assertIn("install.tests.test_readiness.ReadinessContractTest.privileged_installer_acceptance",
                      privileged)
        self.assertEqual(set(job_of(workflow, "Check native Mac host")), set(MATRIX_JOBS))
        self.assertEqual(
            [line.removeprefix("        if: ") for line in step_lines(workflow, "Check native Mac host")
             if line.startswith("        if:")],
            [MAC],
        )
        self.assertIn("from scripts.m12_native import native_host; native_host()",
                      step_run(workflow, "Check native Mac host"))
        for job in MATRIX_JOBS:
            with self.subTest(job=job):
                names = step_names(workflow, job)
                position = names.index("Check native Mac host")
                self.assertLessEqual(set(names[:position]),
                                     {"Checkout", "Install pinned Node", "Check Node version"})
        self.assertEqual(set(job_of(workflow, "Provision native Linux protection prerequisites")),
                         {"test", "flow-agent", "flow-coverage"})
        for job, first in (("test", "Run tests"), ("flow-agent", "Build native installation artifacts"),
                           ("flow-coverage", "Build native installation artifacts")):
            names = step_names(workflow, job)
            self.assertLess(names.index("Provision native Linux protection prerequisites"),
                            names.index(first))

    def test_versions_come_from_their_canonical_project_files(self) -> None:
        workflow = workflow_text()
        with (ROOT / "rust-toolchain.toml").open("rb") as toolchain_file:
            rust_version = tomllib.load(toolchain_file)["toolchain"]["channel"]

        self.assertEqual(
            (ROOT / ".node-version").read_text(encoding="utf-8"),
            f"{NODE_VERSION}\n",
        )
        self.assertEqual(PACKAGE["engines"]["node"], ">=24.15.0")
        self.assertGreaterEqual(
            tuple(map(int, NODE_VERSION.split("."))),
            tuple(map(int, PACKAGE["engines"]["node"][2:].split("."))),
        )
        self.assertRegex(PACKAGE["packageManager"], r"^pnpm@\d+\.\d+\.\d+$")
        self.assertIn(
            "node-version-file: .node-version",
            "\n".join(step_lines(workflow, "Install pinned Node")),
        )
        self.assertIn(
            "persist-credentials: false",
            "\n".join(step_lines(workflow, "Checkout")),
        )
        for job in jobs(workflow):
            if job != "gates":
                self.assertEqual(step_names(workflow, job)[0], "Checkout", job)
        self.assertIn(".node-version", step_run(workflow, "Check Node version"))
        self.assertIn("package.json", step_run(workflow, "Enable Corepack"))
        self.assertIn("rust-toolchain.toml", step_run(workflow, "Select pinned Rust"))
        self.assertNotIn(rust_version, workflow)
        self.assertNotIn("check-latest:", workflow)
        tools = re.findall(r"^          tool: (.+)$", workflow, re.MULTILINE)
        versions = {}
        for tool in ",".join(tools).split(","):
            name, version = tool.split("@")
            self.assertEqual(versions.setdefault(name, version), version, name)

    def test_liquid_build_hook_uses_the_pinned_rust(self) -> None:
        with (ROOT / "rust-toolchain.toml").open("rb") as root_file:
            pinned = tomllib.load(root_file)["toolchain"]
        with (ROOT / "liquid" / "liquid-bridge" / "rust-toolchain.toml").open("rb") as bridge_file:
            bridge = tomllib.load(bridge_file)["toolchain"]

        self.assertEqual({key: value for key, value in bridge.items() if key != "targets"}, pinned)

    def test_minimum_node_exercises_tooling_after_the_pinned_gates(self) -> None:
        workflow = workflow_text()
        names = ("Select minimum Node", "Install minimum Node", "Check minimum Node tooling")
        for name in names:
            assert_step_state(self, workflow, name, job="checks", condition=f"{PRODUCT} && {UBUNTU}")
        selection = step_run(workflow, names[0])
        self.assertIn("package.json", selection)
        self.assertIn(".engines.node", selection)
        self.assertIn("$env:GITHUB_OUTPUT", selection)
        self.assertIn(
            "node-version: ${{ steps.minimum-node.outputs.version }}",
            "\n".join(step_lines(workflow, names[1])),
        )
        proof = step_run(workflow, names[2])
        self.assertIn('node scripts/run-python.mjs -m unittest discover -s tests -p "test_*.py"', proof)
        self.assertIn("node scripts/check-html-render.mjs", proof)
        order = step_names(workflow, "checks")
        self.assertEqual(order[-3:], list(names))

    def test_corepack_is_explicitly_provisioned_before_use(self) -> None:
        workflow = workflow_text()
        assert_step_state(self, workflow, "Install pinned Corepack", job="checks")
        provision = step_run(workflow, "Install pinned Corepack")
        self.assertIn("Join-Path $env:RUNNER_TEMP watershed-node-tools", provision)
        self.assertRegex(
            provision,
            r"npm install --global --prefix \$toolsRoot corepack@\d+\.\d+\.\d+",
        )
        self.assertIn("Join-Path $toolsRoot bin", provision)
        self.assertIn("$env:GITHUB_PATH", provision)
        order = step_names(workflow, "checks")
        self.assertLess(order.index("Install pinned Corepack"), order.index("Enable Corepack"))

    def test_remote_actions_are_reviewed_and_immutable(self) -> None:
        workflow = workflow_text()
        seen = set()
        for line in workflow.splitlines():
            match = re.match(r"^\s*(?:-\s+)?uses:\s*([^\s#]+)", line)
            if match is None or match.group(1).startswith("./"):
                continue
            reference = match.group(1)
            self.assertRegex(reference, r"^[^@/\s]+/[^@\s]+@[0-9a-f]{40}$")
            action, sha = reference.rsplit("@", 1)
            self.assertEqual(sha, ACTION_PINS[action])
            seen.add(action)
        self.assertEqual(seen, set(ACTION_PINS))

    def test_downloaded_tools_are_checked_against_pinned_hashes(self) -> None:
        workflow = workflow_text()
        for step, pins in (
            ("Install pinned Flutter", ("FLUTTER_LINUX_SHA256", "FLUTTER_MACOS_ARM64_SHA256")),
            ("Install pinned lychee", ("LYCHEE_LINUX_SHA256", "LYCHEE_MACOS_ARM64_SHA256")),
        ):
            block = "\n".join(step_lines(workflow, step))
            for pin in pins:
                self.assertRegex(block, pin + r": [0-9a-f]{64}\n", step)
            run = step_run(workflow, step)
            self.assertIn('curl -fsSL -o "$RUNNER_TEMP/$archive"', run, step)
            self.assertIn('echo "$sha  $RUNNER_TEMP/$archive" | shasum -a 256 --check --strict', run, step)
        self.assertIn(
            "version=\"$(sed -n 's/^  flutter: //p' liquid/app/pubspec.yaml)\"",
            step_run(workflow, "Install pinned Flutter"),
        )
        self.assertNotIn("lychee@", workflow)

    def test_liquid_terminal_library_builds_from_pinned_ghostty_source(self) -> None:
        workflow = workflow_text()
        pubspec = (ROOT / "liquid" / "app" / "pubspec.yaml").read_text(encoding="utf-8")
        self.assertIn("libghostty: 0.0.13\n", pubspec)
        self.assertIn("flterm: 0.0.6\n", pubspec)
        self.assertIn("    libghostty:\n      source: compile\n", pubspec)
        zig = "\n".join(step_lines(workflow, "Install pinned Zig and Ghostty source"))
        for pin in ("ZIG_LINUX_X86_64_SHA256", "ZIG_MACOS_ARM64_SHA256"):
            self.assertRegex(zig, pin + r": [0-9a-f]{64}\n")
        self.assertRegex(zig, r"GHOSTTY_COMMIT: [0-9a-f]{40}\n")
        run = step_run(workflow, "Install pinned Zig and Ghostty source")
        self.assertIn("shasum -a 256 --check --strict", run)
        self.assertIn('git -C "$cache" fetch --depth 1 https://github.com/ghostty-org/ghostty.git "$GHOSTTY_COMMIT"', run)
        self.assertIn('cache="liquid/app/.dart_tool/hooks_runner/shared/libghostty/build/ghostty-source-${GHOSTTY_COMMIT:0:12}"', run)
        self.assertIn('echo "$RUNNER_TEMP/zig" >> "$GITHUB_PATH"', run)
        self.assertNotIn("GHOSTTY_SRC=", workflow)
        self.assertNotIn("ghostty-org/ghostty/archive", workflow)

    def test_a_newer_run_supersedes_its_branch_or_pull_request_but_not_main(self) -> None:
        lines = workflow_text().splitlines()
        start = lines.index("concurrency:")
        self.assertEqual(lines[start + 1 : start + 3], [
            "  group: ci-${{ github.event_name }}-"
            "${{ github.ref == 'refs/heads/main' && github.sha || github.ref }}",
            "  cancel-in-progress: true",
        ])

    def test_topic_branches_run_ci_through_their_pull_request_or_on_request(self) -> None:
        workflow = workflow_text()
        self.assertEqual(ci_push_branches(workflow), ("main",))
        self.assertIn("\n  pull_request:\n    branches: [main]\n", workflow)
        self.assertIn("\n  workflow_dispatch:\n", workflow)

    def test_ci_branch_parser_ignores_comments_and_other_trigger_keys(self) -> None:
        workflow = """on:
  push:
    paths:
      - "feat/**"
    branches:
      # "fix/**"
      - main
    tags:
      - "v*"
"""
        self.assertEqual(ci_push_branches(workflow), ("main",))

    def test_ci_parser_resolves_steps_and_stops_at_sibling_fields(self) -> None:
        command = "        run: |\n          first\n\n          second\n"
        environment = '        env:\n          RUST_BACKTRACE: "1"\n'
        for step in (environment + command, command + environment):
            with self.subTest(step=step):
                workflow = (f"jobs:\n  first:\n    steps:\n      - &example\n        name: Example\n{step}"
                            "  second:\n    steps:\n      - *example\n    env:\n      A: b\n")
                self.assertEqual(step_run(workflow, "Example"), "first\n\nsecond")
                self.assertEqual(job_of(workflow, "Example"), ["first", "second"])

    def test_folded_run_blocks_join_plain_lines_and_refuse_other_line_breaks(self) -> None:
        head = "jobs:\n  first:\n    steps:\n      - name: Example\n        run: >-\n"
        self.assertEqual(step_run(head + "          first\n          second\n", "Example"), "first second")
        for body in ("          import sys;\n            # comment\n          sys.exit(7)\n",
                     "          first\n\n          second\n"):
            with self.subTest(body=body), self.assertRaisesRegex(AssertionError, "folded"):
                step_run(head + body, "Example")

    def test_feature_gated_evidence_reporters_are_registered(self) -> None:
        manifest = tomllib.loads(
            (ROOT / "flow-agent" / "flow-agent-core" / "Cargo.toml").read_text(
                encoding="utf-8"
            )
        )
        examples = {example["name"]: example for example in manifest["example"]}
        self.assertEqual(
            examples["m11_budgets"]["required-features"], ["m11-budget-evidence"]
        )
        self.assertEqual(
            examples["m12_executor_startup"]["required-features"],
            ["m12-startup-evidence"],
        )
        self.assert_ci_gate_contract(workflow_text())

    def test_mandatory_gate_mutations_are_rejected(self) -> None:
        workflow = workflow_text()
        installer = "\n".join(step_lines(workflow, "Run M1.2 installer contract tests"))
        mutations = (
            workflow.replace("cargo fmt --all --check", "true", 1),
            workflow.replace("report --fail-under-lines 85", "report --fail-under-lines 84", 1),
            workflow.replace("flutter test --coverage", "flutter test", 1),
            workflow.replace("node ../../scripts/check-dart-coverage.mjs", "true", 1),
            workflow.replace("cargo audit", "true", 1),
            workflow.replace("node scripts/check-html-render.mjs", "true", 1),
            *(workflow.replace(f"      - name: {name}\n",
                               f"      - name: {name}\n        continue-on-error: true\n", 1)
              for name in ("Run tests", "Run Rustdoc tests")),
            workflow.replace("--example m11_budgets", "--example m12_executor_startup", 1),
            workflow.replace("--example m12_executor_startup", "--example m11_budgets", 1),
            workflow.replace('-- --executor "$M12_INSTALLED_EXECUTOR"', "--", 1),
            workflow.replace('--executor "$M12_INSTALLED_EXECUTOR"',
                             f'--executor "$PWD/{M12_EXECUTOR}"', 1),
            workflow.replace("--test native_contract", "--test absent", 1),
            workflow.replace("--test native_flow_owned_write_protection", "--test absent", 1),
            workflow.replace("cargo llvm-cov show-env --sh", "true", 1),
            workflow.replace('eval "$(cargo llvm-cov show-env --sh)"\n          cargo llvm-cov clean --workspace',
                             'cargo llvm-cov clean --workspace\n          eval "$(cargo llvm-cov show-env --sh)"', 1),
            workflow.replace("cargo llvm-cov report", "true", 1),
            workflow.replace('export M12_COVERAGE_BIN_DIR="$CARGO_LLVM_COV_TARGET_DIR/debug"',
                             'export M12_COVERAGE_BIN_DIR="target/m12-standard/release"', 1),
            workflow.replace('/bin/sh scripts/run-m12-readiness-negatives.sh', "true", 1),
            workflow.replace("install.tests.test_install install.tests.test_readiness",
                             "install.tests.test_install", 1),
            workflow.replace(installer, installer + f"\n        if: {UBUNTU}", 1),
            workflow.replace("          $RUST_PACKAGES\n", "          -p liquid_bridge\n", 1),
            workflow.replace(LIQUID_COVERAGE_PACKAGES, "-p liquid_bridge", 1),
            workflow.replace('--ignore-filename-regex "$COVERAGE_EXCLUSIONS"',
                             "--ignore-filename-regex 'liquid'", 1),
            workflow[::-1].replace('--ignore-filename-regex "$COVERAGE_EXCLUSIONS"'[::-1],
                                   "--ignore-filename-regex 'liquid'"[::-1], 1)[::-1],
            workflow.replace(f"if: {LIQUID}\n", f"if: {PRODUCT} && {UBUNTU}\n", 1),
        )
        for index, mutated in enumerate(mutations):
            self.assertTrue(mutated != workflow, f"mutation {index} must exercise an existing gate")
            with self.subTest(mutation=index), self.assertRaises(AssertionError):
                self.assert_ci_gate_contract(mutated)

    def assert_ci_gate_contract(self, workflow: str) -> None:
        self.assertFalse(
            any(line.startswith("    continue-on-error:") for line in workflow.splitlines())
        )
        commands = {
            "Check formatting": "cargo fmt --all --check",
            "Check lints": "cargo clippy --locked --workspace --all-targets --all-features -- -D warnings",
            "Check RustSec advisories": "cargo audit",
            "Check dependency policy": "cargo deny check",
            "Check Node advisories": "pnpm audit",
        }
        for name, command in commands.items():
            assert_step_state(self, workflow, name, job="checks", condition=PRODUCT)
            self.assertEqual(step_run(workflow, name), command)
        assert_step_state(self, workflow, "Render HTML docs", job="checks")
        self.assertEqual(
            step_run(workflow, "Render HTML docs"), "node scripts/check-html-render.mjs"
        )
        assert_step_state(
            self, workflow, "Install pinned T3 Code", job="test",
            condition="needs.scope.outputs.meta_harness == 'true' || "
            "needs.scope.outputs.liquid == 'true'",
        )
        self.assertEqual(
            step_run(workflow, "Install pinned T3 Code"),
            't3="$(node scripts/install-t3.mjs "$RUNNER_TEMP/t3")"\n'
            'echo "META_HARNESS_T3=$t3" >> "$GITHUB_ENV"',
        )
        assert_step_state(
            self, workflow, "Install pinned T3 Code for the workspace coverage", job="flow-coverage",
        )
        self.assertEqual(
            step_run(workflow, "Install pinned T3 Code for the workspace coverage"),
            step_run(workflow, "Install pinned T3 Code"),
        )

        assert_step_state(self, workflow, "Run M1.2 installer contract tests", job="flow-agent")
        self.assertEqual(
            folded_tokens(workflow, "Run M1.2 installer contract tests"),
            ["node", "scripts/run-python.mjs", "-m", "unittest",
             "install.tests.test_install", "install.tests.test_readiness"],
        )

        self.assertIn("      RUST_PACKAGES: ${{ needs.scope.outputs.rust_packages }}", jobs(workflow)["test"])
        assert_step_state(self, workflow, "Run tests", job="test",
                          condition="(needs.scope.outputs.flow_agent == 'true' && "
                          "github.event_name != 'pull_request') || "
                          "(needs.scope.outputs.flow_agent != 'true' && "
                          "needs.scope.outputs.liquid != 'true')")
        self.assertEqual(
            folded_tokens(workflow, "Run tests"),
            ["cargo", "nextest", "run", "--no-fail-fast", "--config", TEST_ISOLATION,
             "--locked", "$RUST_PACKAGES", "--all-targets", "--all-features"],
        )
        assert_step_state(self, workflow, "Run Rustdoc tests", job="test")
        self.assertEqual(
            folded_tokens(workflow, "Run Rustdoc tests"),
            ["cargo", "--config", ".cargo/test-isolation.toml", "test", "--locked",
             "$RUST_PACKAGES", "--all-features", "--doc"],
        )
        names = step_names(workflow, "test")
        self.assertLess(names.index("Run Rustdoc tests"), names.index("Check Liquid coverage"))

        exclusions = next(line.removeprefix("  COVERAGE_EXCLUSIONS: ")
                          for line in workflow.splitlines()
                          if line.startswith("  COVERAGE_EXCLUSIONS: "))
        exclusions = shlex.split(exclusions)[0]
        self.assertIn(EVIDENCE_ONLY_UNIX_RUNNER_PATTERN, exclusions)
        self.assertIn(r"liquid[\\/]liquid-bridge[\\/]src[\\/]frb_generated\.rs$", exclusions)
        self.assertIn(r"meta-harness[\\/]meta-harness-cli[\\/]src[\\/]main\.rs$", exclusions)
        report = ["cargo", "llvm-cov", "report", "--fail-under-lines", "85",
                  "--ignore-filename-regex", "$COVERAGE_EXCLUSIONS", "--show-missing-lines"]

        native_lines = assert_step_state(
            self, workflow, "Check native coverage and installation acceptance", job="flow-coverage")
        self.assertIn("        shell: bash", native_lines)
        native = step_run(workflow, "Check native coverage and installation acceptance")
        ordered = (
            'eval "$(cargo llvm-cov show-env --sh)"',
            "cargo llvm-cov clean --workspace",
            "cargo build --locked -p flow-agent-cli -p flow-agent-executor",
            'export M12_COVERAGE_BIN_DIR="$CARGO_LLVM_COV_TARGET_DIR/debug"',
            "/bin/sh scripts/run-m12-installer-acceptance.sh",
            "cargo nextest run",
            "/bin/sh scripts/run-m12-readiness-negatives.sh",
            "cargo llvm-cov report --fail-under-lines 85",
        )
        for command in ordered:
            self.assertIn(command, native)
        positions = [native.index(command) for command in ordered]
        self.assertEqual(positions, sorted(positions))
        self.assertEqual(native.count("cargo nextest run"), 1)
        native_test = native[native.index("cargo nextest run"):
                             native.index("/bin/sh scripts/run-m12-readiness-negatives.sh")]
        self.assertEqual(shlex.split(native_test.replace("\\\n", " ")), [
            "cargo", "nextest", "run", "--no-fail-fast", "--config", TEST_ISOLATION, "--locked",
            "--workspace", "--all-targets", "--all-features",
        ])
        self.assertEqual(
            shlex.split(native[native.index("cargo llvm-cov report"):].replace("\\\n", " ")),
            report,
        )

        liquid_lines = assert_step_state(self, workflow, "Check Liquid coverage", job="test",
                                         condition=LIQUID)
        self.assertIn("        shell: bash", liquid_lines)
        liquid = step_run(workflow, "Check Liquid coverage").replace("\\\n", " ").splitlines()
        self.assertEqual([shlex.split(line) for line in liquid], [
            ["eval", "$(cargo llvm-cov show-env --sh)"],
            ["cargo", "llvm-cov", "clean", "--workspace"],
            ["cargo", "nextest", "run", "--no-fail-fast", "--config", TEST_ISOLATION, "--locked",
             *LIQUID_COVERAGE_PACKAGES.split(), "--all-targets", "--all-features"],
            report,
        ])
        for forbidden in ("--release", "--target ", "--coverage-target-only", "docker ",
                          "runuser ", "systemctl ", "--skip", "|| true"):
            self.assertNotIn(forbidden, native)
            self.assertNotIn(forbidden, "\n".join(liquid))

        self.assert_evidence_gate(
            workflow,
            milestone="M1.1",
            job="m11-evidence",
            run_name="Run M1.1 performance evidence",
            run_id="m11_evidence",
            feature="m11-budget-evidence",
            example="m11_budgets",
            artifact="m11-performance-evidence",
            output="target/m11-performance/m11-performance-evidence.jsonl",
        )
        self.assert_evidence_gate(
            workflow,
            milestone="M1.2",
            job="flow-agent",
            run_name="Run M1.2 executor startup evidence",
            run_id="m12_startup_evidence",
            feature="m12-startup-evidence",
            example="m12_executor_startup",
            artifact="m12-executor-startup-evidence",
            output="target/m12-startup/m12-executor-startup.jsonl",
        )
        self.assert_m12_release_boundary(workflow)
        self.assert_liquid_gates(workflow)
        link_step = step_run(workflow, "Check documentation links")
        self.assertIn("scripts/list-tracked-files.mjs '*.md' '*.html'", link_step)
        self.assertIn("lychee --no-progress --include-fragments -- @docs", link_step)

    def assert_evidence_gate(
        self,
        workflow: str,
        *,
        milestone: str,
        job: str,
        run_name: str,
        run_id: str,
        feature: str,
        example: str,
        artifact: str,
        output: str,
    ) -> None:
        run_lines = assert_step_state(self, workflow, run_name, job=job, continue_on_error=True)
        self.assertIn(f"        id: {run_id}", run_lines)
        run = step_run(workflow, run_name)
        self.assertIn("cargo run --locked -p flow-agent-core --release", run)
        self.assertIn(f"--features {feature} --example {example}", run)
        if milestone == "M1.2":
            self.assertIn('-- --executor "$M12_INSTALLED_EXECUTOR"', run)
            artifact += "-${{ matrix.os }}"
        self.assertIn(f"> {output}", run)

        upload_name = f"Upload {milestone} " + (
            "performance evidence" if milestone == "M1.1" else "executor startup evidence"
        )
        upload = assert_step_state(self, workflow, upload_name, job=job, condition="always()")
        joined = "\n".join(upload)
        self.assertIn(f"name: {artifact}", joined)
        self.assertIn(f"path: {output}", joined)
        self.assertIn("if-no-files-found: error", joined)

        enforce_name = f"Enforce {milestone} " + (
            "evidence integrity" if milestone == "M1.1" else "executor startup evidence"
        )
        assert_step_state(self, workflow, enforce_name, job=job,
                          condition=f"always() && steps.{run_id}.outcome != 'success'")
        self.assertEqual(step_run(workflow, enforce_name), "exit 1")

    def assert_m12_release_boundary(self, workflow: str) -> None:
        job = "flow-agent"
        self.assertEqual(job_of(workflow, "Build native installation artifacts"), [job, "flow-coverage"])
        self.assertEqual([line for line in step_lines(workflow, "Build native installation artifacts")
                          if line.startswith("        if:")], [])
        coverage_order = step_names(workflow, "flow-coverage")
        accepted = ("Build native installation artifacts", "Package native download",
                    "Check native coverage and installation acceptance", "Retain tested native download")
        self.assertEqual([coverage_order.index(name) for name in accepted],
                         sorted(coverage_order.index(name) for name in accepted))
        build = step_run(workflow, "Build native installation artifacts")
        self.assertIn("cargo build --locked --release -p flow-agent-cli -p flow-agent-executor "
                      "--target-dir target/m12-standard", build)
        self.assertIn("cargo build --locked --release -p flow-agent-cli "
                      "--features m12-install-acceptance --target-dir target/m12-acceptance", build)
        self.assertIn(f"{M12_EXECUTOR} --probe", build)
        stage = "Stage native Executor installation"
        stage_lines = assert_step_state(self, workflow, stage, job=job)
        self.assertIn("        shell: python", stage_lines)
        order = step_names(workflow, job)
        self.assertLess(order.index("Build native installation artifacts"), order.index(stage))
        self.assertLess(order.index(stage), order.index("Run native release Executor acceptance"))
        release = step_run(workflow, "Run native release Executor acceptance")
        self.assertIn('FLOW_EXECUTOR_UNDER_TEST="$M12_INSTALLED_EXECUTOR"', release)
        self.assertIn("cargo nextest run --locked -p flow-agent-executor "
                      "--test native_contract --test native_flow_owned_write_protection", release)
        self.assertNotIn("--skip", release)
        assert_step_state(self, workflow, "Run public Custom Executor conformance", job=job)
        conformance = step_run(workflow, "Run public Custom Executor conformance")
        self.assertIn("--example custom_executor_conformance", conformance)
        self.assertIn('--executor "$M12_INSTALLED_EXECUTOR"', conformance)
        assert_step_state(self, workflow, "Check Flow build targets", job=job)

        prerequisites_lines = step_lines(workflow, "Provision native Linux protection prerequisites")
        self.assertIn(f"        if: {UBUNTU} && needs.scope.outputs.flow_agent == 'true'",
                      prerequisites_lines)
        prerequisites = step_run(workflow, "Provision native Linux protection prerequisites")
        for required in ("--no-install-recommends bubblewrap apparmor",
                         "/usr/bin/bwrap flags=(unconfined)", "userns,",
                         "apparmor_parser --replace /etc/apparmor.d/watershed-bwrap-userns",
                         'test "$(sysctl -n kernel.apparmor_restrict_unprivileged_userns)" = 1'):
            self.assertIn(required, prerequisites)
        for forbidden in ("sysctl -w", "sysctl --write", "systemctl ", "useradd ", "docker ",
                          "official_linux", "linux_support", "static-self-reexec"):
            self.assertNotIn(forbidden, workflow)

        package = step_run(workflow, "Package native download")
        self.assertIn("scripts/package_flow_agent.py", package)
        self.assertIn("--binaries target/m12-standard/release", package)
        self.assertIn("--output target/m12-download", package)
        assert_step_state(self, workflow, "Package native download", job="flow-coverage")
        retained = assert_step_state(self, workflow, "Retain tested native download", job="flow-coverage")
        self.assertIn("          path: target/m12-download/", retained)
        self.assertIn("          if-no-files-found: error", retained)

    def assert_liquid_gates(self, workflow: str) -> None:
        assert_step_state(self, workflow, "Install pinned Flutter", job="liquid")
        for name, condition in (("Check the Liquid app", UBUNTU),
                                ("Check the Liquid app on macOS", MAC),
                                ("Check the generated Liquid bridge", UBUNTU),
                                ("Check the Liquid key helper", MAC)):
            assert_step_state(self, workflow, name, job="liquid", condition=condition)
        assert_step_state(self, workflow, "Build the Liquid macOS app", job="liquid", condition=MAC)
        assert_step_state(self, workflow, "Run the Liquid macOS app tests", job="liquid", condition=MAC)
        self.assertEqual(
            shlex.split(step_run(workflow, "Run the Liquid macOS app tests")),
            ["xcodebuild", "test", "-workspace", "macos/Runner.xcworkspace", "-scheme", "Runner",
             "-destination", "platform=macOS"],
        )
        codegen = step_lines(workflow, "Check the generated Liquid bridge", "liquid")
        version = next(line.split(": ")[1] for line in codegen if "FRB_VERSION:" in line)
        self.assertIn(f"  flutter_rust_bridge: {version}\n",
                      (ROOT / "liquid/app/pubspec.yaml").read_text())
        self.assertRegex("\n".join(codegen), r"FRB_CODEGEN_SHA256: [0-9a-f]{64}\n")
        self.assertEqual(step_run(workflow, "Check the generated Liquid bridge").splitlines(), [
            "test \"$(sed -n 's/^  flutter_rust_bridge: //p' liquid/app/pubspec.yaml)\" = "
            "\"$FRB_VERSION\"",
            'archive="flutter_rust_bridge_codegen-x86_64-unknown-linux-gnu-v$FRB_VERSION.tgz"',
            'curl -fsSL -o "$RUNNER_TEMP/$archive" '
            '"https://github.com/fzyzcjy/flutter_rust_bridge/releases/download/v$FRB_VERSION/$archive"',
            'echo "$FRB_CODEGEN_SHA256  $RUNNER_TEMP/$archive" | sha256sum --check --strict',
            'tar -xzf "$RUNNER_TEMP/$archive" -C "$RUNNER_TEMP"',
            '(cd liquid/app && "$RUNNER_TEMP/flutter_rust_bridge_codegen" generate)',
            "cargo fmt --all",
            "git diff --exit-code -- liquid",
            'test -z "$(git status --porcelain -- liquid)"',
        ])
        names = step_names(workflow, "liquid")
        self.assertLess(names.index("Build the Liquid macOS app"),
                        names.index("Run the Liquid macOS app tests"))
        self.assertEqual(
            step_run(workflow, "Check the Liquid app").splitlines(),
            ["flutter pub get --enforce-lockfile", "flutter analyze", "flutter test --coverage",
             "node ../../scripts/check-dart-coverage.mjs"],
        )
        self.assertIn("        working-directory: liquid/app",
                      step_lines(workflow, "Check the Liquid app", "liquid"))
        self.assertEqual(
            step_run(workflow, "Check the Liquid app on macOS").splitlines(),
            ["flutter pub get --enforce-lockfile", "flutter analyze", "flutter test"],
        )
        self.assertEqual(step_run(workflow, "Check the Liquid key helper"),
                         "sh liquid/app/macos/LiquidKey/test.sh")
        self.assertFalse(any("sudo " in "\n".join(lines)
                             for lines in job_steps(workflow, "liquid").values()))

    def test_native_probe_check_requires_readiness(self) -> None:
        build = shlex.split(step_run(workflow_text(), "Build native installation artifacts"))
        command = build[build.index("-c") + 1]
        for ready in (True, False):
            with self.subTest(ready=ready):
                result = subprocess.run(
                    [sys.executable, "-c", command], input=json.dumps({"ready": ready}),
                    capture_output=True, text=True, timeout=10,
                )
                self.assertEqual(result.returncode == 0, ready, result.stderr)

    def test_installer_receipt_check_requires_active_native_protection(self) -> None:
        installer = M12_INSTALLER_ACCEPTANCE.read_text(encoding="utf-8")
        command = installer.split("<<'PY'\n", 1)[1].split("\nPY", 1)[0]
        with tempfile.TemporaryDirectory(prefix="m12 receipt ") as temporary:
            home = Path(temporary)
            log = home / "workspaces/workspace-v1-test/sessions/session/runs/run/run-log.jsonl"
            log.parent.mkdir(parents=True)
            for platform, backend in (("ubuntu-24.04-x86_64", "bubblewrap-seccomp"),
                                      ("macos-27-aarch64", "seatbelt")):
                for active in (True, False):
                    with self.subTest(platform=platform, active=active):
                        records = [
                            {"record_type": kind, "attempt_kind": "provider", "outcome": "completed"}
                            for _ in range(2) for kind in ("intent", "terminal-result")
                        ]
                        records.append({
                            "record_type": "terminal-result", "attempt_kind": "tool",
                            "tool_id": "echo", "outcome": "completed", "exit_code": 0,
                            "durable_output": {
                                "schema": "flow-tool-attempt-output-v1", "request_hash": "sha256:" + "a" * 64,
                                "enforcement": {
                                    "executor": "flow-executor", "executor_version": "test",
                                    "platform": platform, "backend": backend, "backend_version": "test",
                                    "flow_owned_write_protection_active": active, "applied_policy_digest": "b" * 64,
                                },
                            },
                        })
                        log.write_text("\n".join(map(json.dumps, records)) + "\n", encoding="utf-8")
                        result = subprocess.run(
                            [sys.executable, "-c", command, str(home), platform, backend],
                            capture_output=True, text=True, timeout=10,
                        )
                        self.assertEqual(result.returncode == 0, active, result.stderr)

    def test_m12_evidence_installs_unique_bytes_from_a_hardlinked_cargo_artifact(self):
        command = step_run(workflow_text(), "Stage native Executor installation")
        with tempfile.TemporaryDirectory(prefix="m12 staging ") as temporary:
            root = Path(temporary).resolve()
            source = root / M12_EXECUTOR
            source.parent.mkdir(parents=True)
            source.write_bytes(b"synthetic release executable\x00\xff")
            alias = source.parent / "deps" / "flow-executor-hash"
            alias.parent.mkdir()
            os.link(source, alias)
            runner = root / "runner temp"
            runner.mkdir()
            environment_file = root / "github-env"
            environment_file.write_text("EXISTING=value\n", encoding="utf-8")
            environment = {**os.environ, "RUNNER_TEMP": str(runner),
                           "GITHUB_ENV": str(environment_file)}
            installed = []
            for _ in range(2):
                result = subprocess.run([sys.executable, "-c", command], cwd=root,
                                        env=environment, capture_output=True, timeout=20)
                self.assertEqual(result.returncode, 0, result.stderr.decode())
                lines = environment_file.read_text(encoding="utf-8").splitlines()
                self.assertEqual(lines[0], "EXISTING=value")
                key, value = lines[-1].split("=", 1)
                self.assertEqual(key, "M12_INSTALLED_EXECUTOR")
                target = Path(value)
                self.assertTrue(target.is_absolute())
                self.assertEqual(target.parent.parent, runner)
                self.assertEqual(target.stat().st_nlink, 1)
                self.assertFalse(target.samefile(source))
                self.assertEqual(target.read_bytes(), source.read_bytes())
                if os.name == "posix":
                    self.assertEqual(target.stat().st_mode & 0o777, 0o755)
                installed.append(target)
            self.assertNotEqual(*installed)
            self.assertEqual(source.stat().st_nlink, 2)
            alias.write_bytes(b"later Cargo rebuild")
            for target in installed:
                self.assertEqual(target.read_bytes(), b"synthetic release executable\x00\xff")

    def test_m12_acceptance_entrypoints_dispatch_helper_and_propagate_exit(self) -> None:
        shell = "/bin/sh" if os.name == "posix" else shutil.which("sh")
        if shell is None:
            self.skipTest("requires a POSIX shell; native CI always runs this boundary")
        with tempfile.TemporaryDirectory(prefix="m12 entrypoints ") as temporary:
            root = Path(temporary)
            node = root / "node"
            node.write_text('#!/bin/sh\nprintf "%s\\n" "$@"\nexit "$M12_TEST_EXIT"\n',
                            encoding="utf-8", newline="\n")
            node.chmod(0o755)
            for script, arguments in (
                (M12_INSTALLER_ACCEPTANCE, ["acceptance", M12_INSTALLER_ACCEPTANCE.as_posix()]),
                (M12_READINESS_NEGATIVES, ["readiness"]),
            ):
                for code in (0, 7):
                    with self.subTest(script=script.name, code=code):
                        result = subprocess.run(
                            [shell, script.as_posix()], cwd=ROOT,
                            env={**os.environ, "PATH": str(root), "RUNNER_TEMP": str(root),
                                 "M12_TEST_EXIT": str(code)},
                            capture_output=True, text=True, timeout=10,
                        )
                        self.assertEqual(result.stdout.splitlines(),
                                         ["scripts/run-python.mjs", "scripts/m12_native.py", *arguments])
                        self.assertEqual(result.returncode, code, result.stderr)
                        self.assertEqual(result.stderr, "")


if __name__ == "__main__":
    unittest.main()
