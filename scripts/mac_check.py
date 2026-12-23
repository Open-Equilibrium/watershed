import argparse
import itertools
import json
import os
import plistlib
import re
import shlex
import shutil
import subprocess
import sys
import tempfile
import time
import tomllib
from pathlib import Path

HOST = "xcode-27"
ON_GITHUB_ONLY = {"Start the Liquid macOS app"}
APP_TESTS = "Run the Liquid macOS app tests"
TEST_IDENTITY = "org.openequilibrium.liquid.tests"
TEST_VARIABLE = "LIQUID_TESTS"
JOB_KEYS = {"name", "needs", "if", "runs-on", "timeout-minutes", "env", "steps"}
RUN_KEYS = {"name", "if", "run", "working-directory"}
SCOPED = re.compile(r"needs\.scope\.outputs\.(\w+) == 'true'( \|\| github\.event_name == 'push')?")
APP_DATA = ("WebKit/{}", "Caches/{}", "HTTPStorages/{}", "HTTPStorages/{}.binarycookies", "Cookies/{}.binarycookies",
            "Saved Application State/{}.savedState", "Preferences/{}.plist")


class Refused(Exception):
    pass


def jobs(workflow):
    result = {}
    for line in workflow.split("\njobs:\n", 1)[1].splitlines():
        if re.fullmatch(r"  [\w-]+:", line):
            result[line.strip(" :")] = []
        else:
            result[list(result)[-1]].append(line)
    return result


def all_steps(workflow):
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
            name = step[0].removeprefix("      - name: ")
            if name in result[job]:
                raise Refused(f"{job} has two steps named {name}")
            result[job][name] = step
    return result


def field(lines, key):
    return next((line.split(": ", 1)[1] for line in lines if re.match(rf"\s+(- )?{key}: ", line)), None)


def run_text(lines):
    start = next(index for index, line in enumerate(lines) if line.startswith("        run:"))
    style = lines[start][13:].strip()
    if style not in ("|", ">-"):
        return style
    body = list(itertools.takewhile(lambda line: line.startswith("          ") or not line.strip(), lines[start + 1:]))
    body = [line[10:] for line in body]
    return (" " if style == ">-" else "\n").join(body).strip()


def keys(lines, indent):
    return {found[1] for line in lines if (found := re.match(rf" {{{indent}}}(?:- )?([\w-]+):", line))}


def values(lines, indent):
    found = (re.fullmatch(rf" {{{indent}}}(\w+): (.+)", line) for line in lines)
    return {match[1]: match[2].strip("'") for match in found if match}


def job_environment(workflow, job, base):
    top = workflow.split("\nenv:\n", 1)[1].split("\n\n", 1)[0].splitlines()
    lines = jobs(workflow)[job]
    found = values(top, 2)
    if "    env:" in lines:
        start = lines.index("    env:") + 1
        found |= values(itertools.takewhile(lambda line: line.startswith("      "), lines[start:]), 6)
    found = {key: value.replace("${{ needs.scope.outputs.base }}", base) for key, value in found.items()}
    unknown = [key for key, value in found.items() if "${{" in value]
    if unknown:
        raise Refused(f"{job} sets {', '.join(unknown)} from an expression this check does not know")
    return found


def plan(workflow, job, scope):
    unknown = keys(jobs(workflow)[job], 4) - JOB_KEYS
    if unknown:
        raise Refused(f"{job} uses {', '.join(sorted(unknown))}, which this check does not know")
    steps = []
    for name, lines in all_steps(workflow)[job].items():
        if name in SETUP:
            steps.append({"name": name, "kind": "setup", "lines": lines})
            continue
        unknown = (keys(lines[:1], 6) | keys(lines, 8)) - RUN_KEYS
        condition = field(lines, "if")
        selected = SCOPED.fullmatch(condition) if condition else None
        if unknown or (condition and not selected) or "        run:" not in "\n".join(lines) or "${{" in run_text(lines):
            raise Refused(f"{job}: this check does not know how to run the step {name!r}")
        kind = "run"
        if selected and scope.get(selected[1]) != "true":
            kind = "unselected"
        elif name in ON_GITHUB_ONLY:
            kind = "github"
        elif name == APP_TESTS:
            kind = "app-tests"
        steps.append({"name": name, "kind": kind, "command": run_text(lines), "folder": field(lines, "working-directory") or "."})
    return steps


def said(root, *command):
    try:
        return subprocess.run(command, cwd=root, check=True, capture_output=True, text=True).stdout.strip()
    except (OSError, subprocess.CalledProcessError) as error:
        raise Refused(f"{' '.join(command)} failed: {getattr(error, 'stderr', None) or error}") from error


def pinned(tool, wanted, found):
    if wanted != found:
        raise Refused(f"{tool} {wanted} is pinned, this Mac has {found}")
    return {tool: found}


def node(root, workflow, lines, tools):
    return pinned("Node", (root / ".node-version").read_text().strip(), said(root, "node", "--version").lstrip("v"))


def rust(root, workflow, lines, tools):
    wanted = tomllib.loads((root / "rust-toolchain.toml").read_text())["toolchain"]["channel"]
    return pinned("Rust", wanted, said(root, "rustc", "--version").split()[1])


def flutter(root, workflow, lines, tools):
    wanted = re.search(r"^  flutter: (\S+)$", (root / "liquid/app/pubspec.yaml").read_text(), re.M)[1]
    return pinned("Flutter", wanted, json.loads(said(root, "flutter", "--version", "--machine"))["frameworkVersion"])


def zig(root, workflow, lines, tools):
    return pinned("Zig", re.search(r"^  ZIG_VERSION: (\S+)$", workflow, re.M)[1], said(root, "zig", "version"))


def test_tools(root, workflow, lines, tools):
    found = {}
    for name, wanted in (tool.split("@") for tool in field(lines, "tool").split(",")):
        found |= pinned(name, wanted, said(root, "cargo", name.removeprefix("cargo-"), "--version").split()[1])
    return found


def t3(root, workflow, lines, tools):
    version = re.search(r"^version\s+(\S+)$", (root / "meta-harness/t3.lock").read_text(), re.M)[1]
    os.environ["META_HARNESS_T3"] = said(root, "node", "scripts/install-t3.mjs", str(tools / "t3"))
    return {"T3 Code": version}


SETUP = {
    "Checkout": None, "Install pinned Node": node, "Select pinned Rust": rust, "Install pinned T3 Code": t3,
    "Install test tools": test_tools, "Install pinned Flutter": flutter, "Install pinned Zig and Ghostty source": zig,
    "Finish the setup": None, "Restore Rust build": None, "Save Rust build": None, "Restore native builds": None,
    "Save native builds": None, "Remove restored native sources": None, "Remove native sources before saving": None,
}


def scopes(root, base):
    with tempfile.TemporaryDirectory() as folder:
        event, output = Path(folder, "event"), Path(folder, "output")
        event.write_text(json.dumps({"pull_request": {"base": {"sha": base}}}))
        output.touch()
        environment = {**os.environ, "GITHUB_EVENT_NAME": "pull_request", "GITHUB_EVENT_PATH": str(event), "GITHUB_OUTPUT": str(output)}
        subprocess.run(["node", "scripts/ci-product-scope.mjs"], cwd=root, env=environment, check=True)
        return dict(line.split("=", 1) for line in output.read_text().splitlines())


def test_targets(run):
    if "TestConfigurations" in run:
        return [target for configuration in run["TestConfigurations"] for target in configuration["TestTargets"]]
    return [target for name, target in run.items() if not name.startswith("__")]


def harm(products, file):
    targets = test_targets(plistlib.loads(file.read_bytes()))
    for target in targets:
        app = Path(target["TestHostPath"].replace("__TESTROOT__", str(products)))
        identity = plistlib.loads((app / "Contents/Info.plist").read_bytes())["CFBundleIdentifier"]
        if identity != TEST_IDENTITY or target.get("EnvironmentVariables", {}).get(TEST_VARIABLE) != "1":
            return f"built only, they would start {identity} with this account's data"
    return None if targets else "built only, they name no test host"


def forget_test_app(products):
    library = Path.home() / "Library"
    subprocess.run(["defaults", "delete", TEST_IDENTITY], capture_output=True)
    for pattern in APP_DATA:
        path = library / pattern.format(TEST_IDENTITY)
        shutil.rmtree(path, ignore_errors=True) if path.is_dir() else path.unlink(missing_ok=True)
    services = "/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister"
    for app in products.glob("*/*.app"):
        subprocess.run([services, "-u", str(app)], capture_output=True)


def app_tests(command, folder, start, wait):
    words = shlex.split(command)
    if words[:2] != ["xcodebuild", "test"] or "\n" in command:
        raise Refused(f"this check does not know how to run {command!r}")
    build = folder / "build/macos-tests"
    products = build / "Build/Products"
    try:
        start(["xcodebuild", "build-for-testing", *words[2:], "-derivedDataPath", str(build)], folder)
        [file] = products.glob("*.xctestrun")
        why = harm(products, file) or wait
        if not why:
            destination = words[words.index("-destination") + 1]
            start(["xcodebuild", "test-without-building", "-xctestrun", str(file), "-destination", destination], folder)
        return why
    finally:
        forget_test_app(products)


def check(root, job, base, tools, start, app_tests_wait=None):
    workflow = (root / ".github/workflows/ci.yml").read_text(encoding="utf-8")
    scope = scopes(root, base)
    result = {"job": field(jobs(workflow)[job], "name"), "versions": {}, "steps": [], "missing": []}
    if scope[job.replace("-", "_")] != "true":
        return {**result, "result": "not selected"}
    steps, waits = plan(workflow, job, scope), []

    def timed(command, folder):
        waits.append(start(command, folder) or 0)

    os.environ.update(job_environment(workflow, job, scope["base"]))
    result["versions"]["Xcode"] = said(root, "xcodebuild", "-version").splitlines()[0].split()[-1]
    result["versions"]["macOS"] = said(root, "sw_vers", "-productVersion")
    for step in steps:
        if step["kind"] == "setup" and SETUP[step["name"]]:
            result["versions"] |= SETUP[step["name"]](root, workflow, step["lines"], tools)
    for step in steps:
        name, kind = step["name"], step["kind"]
        waits.clear()
        why, began, folder = None, time.time(), root / step.get("folder", ".")
        if kind == "github":
            why = "runs on GitHub only"
        elif kind == "app-tests":
            why = app_tests(step["command"], folder, timed, app_tests_wait)
        elif kind == "run":
            timed(["bash", "-e", "-c", step["command"]], folder)
        if why:
            result["missing"].append({"name": name, "why": why})
            print(f"mac-check: {name}: not run, {why}", flush=True)
        elif kind in ("run", "app-tests"):
            result["steps"].append({"name": name, "seconds": round(time.time() - began - sum(waits))})
            print(f"mac-check: {name}: passed in {result['steps'][-1]['seconds']} s", flush=True)
    left = [step for step in result["missing"] if step["name"] not in ON_GITHUB_ONLY]
    return {**result, "result": "incomplete" if left else "passed"}


def mac_jobs(workflow):
    return [job for job, lines in jobs(workflow).items() if field(lines, "runs-on") == HOST]


def main():
    root = Path(__file__).resolve().parents[1]
    workflow = (root / ".github/workflows/ci.yml").read_text(encoding="utf-8")
    parser = argparse.ArgumentParser(description="Runs the steps of a macOS CI job for this checkout on this Mac.")
    parser.add_argument("job", choices=mac_jobs(workflow))
    parser.add_argument("--base", default="origin/main")
    options = parser.parse_args()
    base = said(root, "git", "rev-parse", f"{options.base}^{{commit}}")
    with tempfile.TemporaryDirectory() as tools:
        result = check(root, options.job, base, Path(tools), lambda command, folder: subprocess.run(command, cwd=folder, check=True).returncode)
    print(json.dumps(result, indent=2))
    return result["result"] == "incomplete"


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (Refused, subprocess.CalledProcessError) as error:
        sys.exit(f"mac-check: {error}")
