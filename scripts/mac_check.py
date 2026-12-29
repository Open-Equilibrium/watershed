import argparse
import contextlib
import fcntl
import hashlib
import itertools
import json
import os
import plistlib
import re
import shlex
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import tomllib
from pathlib import Path

HOST = "xcode-27"
ON_GITHUB_ONLY = {"Start the Liquid macOS app": "sh liquid/app/macos/RunnerTests/start.sh "}
APP_TESTS = "Run the Liquid macOS app tests"
OWNED = "with-the-test-identity"
RESULT = "-resultBundlePath"
TEST_IDENTITY = "org.openequilibrium.liquid.tests"
TEST_VARIABLE = "LIQUID_TESTS"
WORKFLOW_KEYS = {"name", "on", "concurrency", "permissions", "env", "jobs"}
JOB_KEYS = {"name", "needs", "if", "runs-on", "timeout-minutes", "env", "steps"}
RUN_KEYS = {"name", "if", "run", "working-directory"}
SCOPED = re.compile(r"needs\.scope\.outputs\.(\w+) == 'true'( \|\| github\.event_name == 'push'| && github\.event_name != 'push')?")
APP_DATA = ("WebKit/{}", "Caches/{}", "HTTPStorages/{}", "HTTPStorages/{}.binarycookies", "Cookies/{}.binarycookies",
            "Saved Application State/{}.savedState", "Preferences/{}.plist")
QUESTIONS = """
import CoreGraphics
import Darwin

guard let windows = CGWindowListCopyWindowInfo([.optionAll], kCGNullWindowID) as? [[CFString: Any]] else { exit(1) }
for window in windows {
  guard let owner = window[kCGWindowOwnerPID] as? pid_t, let number = window[kCGWindowNumber] else { continue }
  var path = [CChar](repeating: 0, count: 4096)
  guard proc_pidpath(owner, &path, 4096) > 0 else { continue }
  let program = String(cString: path).split(separator: "/").last ?? ""
  if ["FontRegistryUIAgent", "SecurityAgent"].contains(program) { print(program, number) }
}
"""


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


def plain(text):
    if re.match(r"[-?:,\[\]{}#&*!|>'\"%@`]", text) or re.search(r"\s#|:\s|:$", text):
        raise Refused(f"this check does not read the YAML value {text}")
    return text


def number(text):
    for read in (float, lambda value: int(value, 0)):
        with contextlib.suppress(ValueError):
            read(text)
            return True
    return False


def value(text):
    if found := re.fullmatch(r"'((?:[^']|'')*)'", text):
        return found[1].replace("''", "'")
    if found := re.fullmatch(r'"([^"\\]*)"', text):
        return found[1]
    if (number(text) and not re.fullmatch("0|[1-9][0-9]*", text)) or text.lower() in ("~", "null", "true", "false"):
        raise Refused(f"this check does not read the YAML value {text}")
    return plain(text)


def command(lines):
    start = next((index for index, line in enumerate(lines) if line.startswith("        run:")), None)
    if start is None:
        raise Refused("a step without a command")
    style = lines[start][13:].strip()
    body = list(itertools.takewhile(lambda line: line.startswith("          ") or not line.strip(), lines[start + 1:]))
    while body and not body[-1].strip():
        body.pop()
    if style not in ("|", ">-") and (body or not plain(style)):
        raise Refused("a command that this check does not read as YAML does")
    if style == ">-" and any(not line.strip() or line.startswith("           ") for line in body):
        raise Refused("a folded command that this check does not read as YAML does")
    return run_text(lines)


def block(lines, indent):
    pad = " " * indent
    if f"{pad}env:" not in lines:
        if any(line.startswith(f"{pad}env:") for line in lines):
            raise Refused("an environment that this check does not read as YAML does")
        return {}
    found = {}
    for line in lines[lines.index(f"{pad}env:") + 1:]:
        if not line.strip() or line.strip().startswith("#"):
            continue
        if not line.startswith(f"{pad} "):
            break
        entry = re.fullmatch(rf"{pad}  (\w+): (.+?)\s*", line)
        if not entry:
            raise Refused(f"this check does not read the YAML line {line.strip()}")
        found[entry[1]] = entry[2]
    return found


def job_environment(workflow, job, base):
    found = block(workflow.split("\njobs:\n", 1)[0].splitlines(), 0) | block(jobs(workflow)[job], 4)
    found = {key: base if text == "${{ needs.scope.outputs.base }}" else value(text) for key, text in found.items()}
    unknown = [key for key, text in found.items() if "${{" in text]
    if unknown:
        raise Refused(f"{job} sets {', '.join(unknown)} from an expression this check does not know")
    return found


def selected(condition, scope, also_on_push):
    if also_on_push and condition == "github.event_name == 'push'":
        return False
    found = SCOPED.fullmatch(condition or "")
    if not found or bool(found[2]) != also_on_push or scope.get(found[1]) not in ("true", "false"):
        raise Refused(f"this check does not know the condition {condition}")
    return scope[found[1]] == "true"


def job_selected(workflow, job, scope):
    lines = jobs(workflow)[job]
    unknown = {line.split(":")[0] for line in workflow.splitlines() if re.match(r"[^\s#]", line)} - WORKFLOW_KEYS | keys(lines, 4) - JOB_KEYS
    if unknown or field(lines, "needs") != "scope":
        raise Refused(f"{job} uses {', '.join(sorted(unknown)) or 'other jobs'}, which this check does not know")
    return selected(field(lines, "if"), scope, False)


def setup_shape(lines):
    if "        wait-all:" in lines:
        return "wait-all"
    if uses := field(lines, "uses"):
        return " ".join([uses.split("@")[0], *sorted(keys(lines, 10))])
    return hashlib.sha256(run_text(lines).encode()).hexdigest()[:16]


def step_plan(name, lines, scope):
    found = keys(lines[:1], 6) | keys(lines, 8)
    if name in SETUP:
        if found - SETUP_KEYS or setup_shape(lines) != SETUP[name][0]:
            raise Refused(f"it is no longer the known setup step; compare what it does and set its shape to {setup_shape(lines)}")
        return {"name": name, "kind": "setup", "lines": lines}
    text, folder = command(lines), plain(field(lines, "working-directory") or ".")
    if found - RUN_KEYS or "${{" in text + folder:
        raise Refused(f"it uses {', '.join(sorted(found - RUN_KEYS)) or 'an expression'}")
    kind = "run"
    if field(lines, "if") == "failure()" and name != APP_TESTS and name not in ON_GITHUB_ONLY:
        kind = "on-failure"
    elif "if" in found and not selected(field(lines, "if"), scope, True):
        kind = "unselected"
    elif name in ON_GITHUB_ONLY:
        kind = "github"
    elif name == APP_TESTS:
        kind = "app-tests"
    if (name == APP_TESTS) != ("xcodebuild" in text) or "\n" in text and name == APP_TESTS:
        raise Refused(f"app tests run only as the step {APP_TESTS!r}")
    if ("RunnerTests/start.sh" in text or name in ON_GITHUB_ONLY) and not text.startswith(ON_GITHUB_ONLY.get(name, "\0")):
        raise Refused("it is not the known step that runs on GitHub only")
    return {"name": name, "kind": kind, "command": text, "folder": folder}


def plan(workflow, job, scope):
    steps = []
    for name, lines in all_steps(workflow)[job].items():
        try:
            steps.append(step_plan(name, lines, scope))
        except Refused as error:
            raise Refused(f"{job}, step {name!r}: {error}") from error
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


SETUP_KEYS = {"name", "id", "if", "uses", "with", "env", "run", "shell", "background", "timeout-minutes", "wait-all"}
SETUP = {
    "Checkout": ("actions/checkout fetch-depth persist-credentials", None),
    "Install pinned Node": ("actions/setup-node node-version-file", node),
    "Select pinned Rust": ("6a133542ffb4b4c8", rust),
    "Install pinned T3 Code": ("2a822aabc878ef13", t3),
    "Install test tools": ("taiki-e/install-action tool", test_tools),
    "Install pinned Flutter": ("ce7acf611e68da1c", flutter),
    "Install pinned Zig and Ghostty source": ("3454b3d67129ff48", zig),
    "Finish the setup": ("wait-all", None),
    "Restore Rust build": ("actions/cache/restore key path restore-keys", None),
    "Remove workspace builds before saving": ("64a21b4fdf5a251d", None),
    "Save Rust build": ("actions/cache/save key path", None),
    "Restore native builds": ("actions/cache/restore key path restore-keys", None),
    "Save native builds": ("actions/cache/save key path", None),
    "Remove restored native sources": ("d88f667ff42dea49", None),
    "Remove native sources before saving": ("e654d581a88e8369", None),
}


def scopes(root, base):
    with tempfile.TemporaryDirectory() as folder:
        event, output = Path(folder, "event"), Path(folder, "output")
        event.write_text(json.dumps({"pull_request": {"base": {"sha": base}}}))
        output.touch()
        environment = {**os.environ, "GITHUB_EVENT_NAME": "pull_request", "GITHUB_EVENT_PATH": str(event), "GITHUB_OUTPUT": str(output)}
        subprocess.run(["node", "scripts/ci-product-scope.mjs", base], cwd=root, env=environment, check=True)
        found = dict(line.split("=", 1) for line in output.read_text().splitlines())
    if found["base"] != base:
        raise Refused(f"the scope was computed against {found['base']}, not {base}")
    return found


def commit(root, base):
    if changes := said(root, "git", "status", "--porcelain", "--untracked-files=all"):
        raise Refused(f"the result would not be the commit's, the tree has changes:\n{changes}")
    if subprocess.run(["git", "merge-base", "--is-ancestor", base, "HEAD"], cwd=root).returncode:
        raise Refused(f"HEAD does not contain the base {base}; merge it first, as GitHub does")
    return {"head": said(root, "git", "rev-parse", "HEAD"), "base": base, "tree": said(root, "git", "rev-parse", "HEAD^{tree}")}


def request(root, job, base):
    workflow = (root / ".github/workflows/ci.yml").read_text(encoding="utf-8")
    scope = scopes(root, base)
    steps = plan(workflow, job, scope) if job_selected(workflow, job, scope) else []
    asked = {"job": field(jobs(workflow)[job], "name"), **commit(root, base),
             "selected": [step["name"] for step in steps if step["kind"] not in ("setup", "unselected", "on-failure")],
             "unselected": [step["name"] for step in steps if step["kind"] == "unselected"],
             "flutter": json.loads(said(root, "node", "scripts/gate.mjs", "--plan", base))["flutter"]}
    return workflow, steps, asked


def covers(result, asked):
    everything = result["flutter"] in ([], ["test"])
    return (result["tree"] == asked["tree"] and set(asked["selected"]) <= set(result["selected"])
            and (everything or result["flutter"] == asked["flutter"]))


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


def forget_test_app():
    library = Path.home() / "Library"
    subprocess.run(["defaults", "delete", TEST_IDENTITY], capture_output=True)
    for pattern in APP_DATA:
        path = library / pattern.format(TEST_IDENTITY)
        shutil.rmtree(path, ignore_errors=True) if path.is_dir() else path.unlink(missing_ok=True)


def unregister(products):
    services = "/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister"
    for app in products.glob("*/*.app"):
        subprocess.run([services, "-u", str(app)], capture_output=True)


@contextlib.contextmanager
def test_identity():
    with open(Path.home() / "Library/Caches" / f"{TEST_IDENTITY}.lock", "a") as lock:
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            print("mac-check: waiting for the app tests of another check", flush=True)
            fcntl.flock(lock, fcntl.LOCK_EX)
        yield


def owned(command):
    with test_identity():
        try:
            subprocess.run(command, check=True)
        finally:
            forget_test_app()


def app_tests(command, folder, start, wait):
    words = shlex.split(command)
    if words[:2] != ["xcodebuild", "test"] or words.count(RESULT) != 1:
        raise Refused(f"this check does not know how to run {command!r}")
    at = words.index(RESULT)
    reported = words[at:at + 2]
    del words[at:at + 2]
    shutil.rmtree(folder / reported[1], ignore_errors=True)
    build = folder / "build/macos-tests"
    products = build / "Build/Products"
    for old in products.glob("*.xctestrun"):
        old.unlink()
    try:
        start(["xcodebuild", "build-for-testing", *words[2:], "-derivedDataPath", str(build)], folder)
        [file] = products.glob("*.xctestrun")
        why = harm(products, file) or wait
        if not why:
            destination = words[words.index("-destination") + 1]
            start([sys.executable, str(Path(__file__).resolve()), OWNED,
                   "xcodebuild", "test-without-building", "-xctestrun", str(file), "-destination", destination, *reported], folder)
        return why
    finally:
        unregister(products)


def questions(root):
    return set(said(root, "xcrun", "swift", "-e", QUESTIONS).splitlines())


def check(root, job, base, tools, start, app_tests_wait=None):
    before, waiting, left = dict(os.environ), questions(root), []
    try:
        return {**checked(root, job, base, tools, start, app_tests_wait), "questions": left}
    finally:
        os.environ.clear()
        os.environ.update(before)
        left += sorted(window.split()[0] for window in questions(root) - waiting)
        if left:
            programs = ", ".join(f"{left.count(name)} {name}" for name in sorted(set(left)))
            print(f"mac-check: {len(left)} new windows of macOS wait for an answer: {programs}", flush=True)


def checked(root, job, base, tools, start, app_tests_wait):
    workflow, steps, asked = request(root, job, base)
    result, waits = {**asked, "versions": {}, "steps": [], "missing": []}, []
    if not steps:
        return {**result, "result": "not selected"}

    def timed(command, folder):
        waits.append(start(command, folder) or 0)

    os.environ.update(job_environment(workflow, job, base))
    xcode = said(root, "xcodebuild", "-version").splitlines()[0].split()[-1]
    pinned("Xcode", HOST.removeprefix("xcode-"), xcode.split(".")[0])
    result["versions"]["Xcode"] = xcode
    result["versions"]["macOS"] = said(root, "sw_vers", "-productVersion")
    for step in steps:
        if step["kind"] == "setup" and SETUP[step["name"]][1]:
            result["versions"] |= SETUP[step["name"]][1](root, workflow, step["lines"], tools)
    for step in steps:
        name, kind = step["name"], step["kind"]
        waits.clear()
        why, began, folder = None, time.time(), root / step.get("folder", ".")
        try:
            if kind == "github":
                why = "runs on GitHub only"
            elif kind == "app-tests":
                why = app_tests(step["command"], folder, timed, app_tests_wait)
            elif kind == "run":
                timed(["bash", "-e", "-c", step["command"]], folder)
        except subprocess.CalledProcessError:
            for later in steps[steps.index(step) + 1:]:
                if later["kind"] == "on-failure":
                    timed(["bash", "-e", "-c", later["command"]], root / later["folder"])
            raise
        if why:
            result["missing"].append({"name": name, "why": why})
            print(f"mac-check: {name}: not run, {why}", flush=True)
        elif kind in ("run", "app-tests"):
            result["steps"].append({"name": name, "seconds": round(time.time() - began - sum(waits))})
            print(f"mac-check: {name}: passed in {result['steps'][-1]['seconds']} s", flush=True)
    if commit(root, base) != {key: asked[key] for key in ("head", "base", "tree")}:
        raise Refused("another commit was checked out during the check")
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
        if sys.argv[1:2] == [OWNED]:
            signal.signal(signal.SIGTERM, lambda number, _: sys.exit(128 + number))
            sys.exit(owned(sys.argv[2:]))
        sys.exit(main())
    except (Refused, subprocess.CalledProcessError) as error:
        sys.exit(f"mac-check: {error}")
