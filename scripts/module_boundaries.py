import bisect
import json
import os
import re
import subprocess
import sys
from collections import Counter
from itertools import accumulate
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
CRATE_MAP = "docs/architecture.md"
BASELINE = "scripts/module_cycles.txt"
CHECKER = "scripts/module_boundaries.py"
BASE_REF = "origin/main"
FORBIDDEN_CRATE_EDGES = (
    (r"meta-harness-.*", r"liquid.*", "Meta-Harness works without Liquid (VISION.md, ADR-0215)"),
    (r"liquid-app-runtime", r"liquid.*", "the App runtime depends on no Liquid crate (rule 16)"),
    (r"liquid-cli", r"(?!liquid-channel$).*", "liq is a thin client of liquid-channel (ADR-0346)"),
    (r"liquid-(core|storage|channel)", r"liquid_bridge", "no core crate depends on the bridge"),
)
EXCLUSIVE_DEPENDENCIES = {
    "flutter_rust_bridge": ({"liquid_bridge"}, "ADR-0216"),
    "read-fonts": ({"liquid-app-runtime"}, "App fonts are read only in the App worker"),
    "rquickjs": ({"liquid-app-runtime"}, "App code runs only in the App worker"),
    "rusqlite": (
        {"liquid-app-runtime", "liquid-storage", "meta-harness-core"},
        "SQL stays in the storage crates and the confined worker",
    ),
    "wuff": ({"liquid-app-runtime"}, "App fonts are read only in the App worker"),
}
DART_GRAPH = ("liquid-app", "liquid/app/lib/src")
DART_GENERATED = re.compile(r"^rust/|\.g\.dart$")
SHARED_UI = {
    "controls", "format", "highlight", "menu", "random_hex", "settings_file", "shortcuts", "text", "theme"
}
FORBIDDEN_DART_EDGES = ((SHARED_UI, {"rust"}, "shared UI does not use the generated bindings"),)
EXCLUSIVE_DART_PACKAGES = {"flutter_math_fork": ("src/latex.dart", "its parser has no limits of its own")}
DART_URI = re.compile(r"dart:[a-z_][a-z0-9_]*")
PACKAGE_URI = re.compile(r"package:([a-z_][a-z0-9_]*)/([A-Za-z0-9_.-]+(?:/[A-Za-z0-9_.-]+)*)")
LOCAL_PATH = re.compile(r"[a-z0-9_.-]+(?:/[a-z0-9_.-]+)*")
URI_RULE = "{} URI must be dart:<name>, package:<name>/<path> without . or .. segments, or a relative path that stays in lib/; local paths use only [a-z0-9_./-]"
DIRECTIVES = {"library", "import", "export", "part"}
FILE_LINES = 1000
FUNCTION_LINES = 100
NOT_DECLARATIONS = {
    "assert", "await", "case", "catch", "const", "else", "final", "for", "if", "in", "is", "new",
    "return", "switch", "throw", "var", "when", "while", "yield",
}
DART_TOKEN = re.compile(
    r"(?P<space>\s+)|(?P<line>//[^\n]*)|(?P<block>/\*)"
    r"|(?P<string>(?:r(?=['\"]))?(?:'''|\"\"\"|'|\"))|(?P<ident>[A-Za-z_$][\w$]*)"
    r"|(?P<number>\d\w*)|(?P<punct>==|\S)",
    re.S,
)


def _block_end(text: str, start: int) -> int:
    depth = 0
    for marker in re.finditer(r"/\*|\*/", text[start:]):
        depth += 1 if marker[0] == "/*" else -1
        if depth == 0:
            return start + marker.end()
    return len(text)


def _string_end(text: str, opening: str, position: int) -> int:
    quote = opening.lstrip("r")
    if opening.startswith("r"):
        end = text.find(quote, position)
        return len(text) if end < 0 else end + len(quote)
    stack: list[str | int] = [quote]
    while stack and position < len(text):
        top = stack[-1]
        if isinstance(top, int):
            match = DART_TOKEN.match(text, position)
            position = match.end()
            if match.lastgroup == "block":
                position = _block_end(text, match.start())
            elif match.lastgroup == "string" and match[0].startswith("r"):
                position = _string_end(text, match[0], position)
            elif match.lastgroup == "string":
                stack.append(match[0])
            elif match[0] in "{}":
                stack[-1] = top + 1 if match[0] == "{" else top - 1
                if stack[-1] < 0:
                    stack.pop()
        elif text.startswith(top, position):
            stack.pop()
            position += len(top)
        elif text[position] == "\\":
            position += 2
        elif text.startswith("${", position):
            stack.append(0)
            position += 2
        elif text[position] == "\n" and len(top) == 1:
            stack.pop()
        else:
            position += 1
    return min(position, len(text))


def lex(text: str, position: int = 0):
    while match := DART_TOKEN.match(text, position):
        kind, end = match.lastgroup, match.end()
        if kind == "block":
            end = _block_end(text, match.start())
        elif kind == "string":
            end = _string_end(text, match[0], end)
        yield kind, match.start(), end
        position = end


def blank(text: str) -> str:
    parts, last = [], 0
    for kind, start, end in lex(text):
        if kind in {"line", "block", "string"}:
            parts += [text[last:start], re.sub(r"[^\n]", " ", text[start:end])]
            last = end
    return "".join(parts) + text[last:]


class Unreadable(Exception):
    pass


def dart_directives(text: str) -> list[tuple[str, str | None, int]]:
    text = text.removeprefix("﻿")
    if text.startswith("#!"):
        tag, newline, rest = text.partition("\n")
        text = " " * len(tag) + newline + rest
    breaks = [match.start() for match in re.finditer("\n", text)]
    stream = (
        (kind, text[start:end], bisect.bisect(breaks, start) + 1)
        for kind, start, end in lex(text)
        if kind not in {"space", "line", "block"}
    )
    tokens: list[tuple[str, str, int]] = []
    found: list[tuple[str, str | None, int]] = []

    def at(index: int) -> tuple[str, str, int]:
        while len(tokens) <= index:
            tokens.append(next(stream, ("end", "", len(breaks) + 1)))
        return tokens[index]

    def expect(index: int, value: str) -> int:
        if at(index)[0] not in {"ident", "punct"} or at(index)[1] != value:
            raise Unreadable(f"expected '{value}'", at(index)[2])
        return index + 1

    def name(index: int) -> int:
        if at(index)[0] != "ident":
            raise Unreadable("expected a name", at(index)[2])
        return index + 1

    def dotted(index: int) -> int:
        index = name(index)
        while at(index)[1] == ".":
            index = name(index + 1)
        return index

    def uri(index: int, directive: str) -> int:
        kind, value, line = at(index)
        if kind != "string":
            raise Unreadable(f"{directive} needs a string URI here", line)
        if at(index + 1)[0] == "string":
            raise Unreadable(f"{directive} URI must be a single string", line)
        literal = re.fullmatch(r"r?('|\")(.*)\1", value, re.S)
        found.append((directive, literal[2] if literal else None, line))
        return index + 1

    index = 0
    try:
        while True:
            while at(index)[1] == "@":
                index = dotted(index + 1)
                if at(index)[1] == "(":
                    depth = 0
                    while True:
                        if at(index)[0] == "end":
                            raise Unreadable("an annotation is not closed", at(index)[2])
                        depth += {"(": 1, ")": -1}.get(at(index)[1], 0)
                        index += 1
                        if depth == 0:
                            break
            kind, value, line = at(index)
            if kind != "ident" or value not in DIRECTIVES:
                if kind in {"end", "ident"} or value == "(":
                    return found
                raise Unreadable("only annotations and directives may precede the first declaration", line)
            if value == "library":
                index = index + 1 if at(index + 1)[1] == ";" else dotted(index + 1)
            elif value == "part" and at(index + 1)[1] == "of":
                index = index + 3 if at(index + 2)[0] == "string" else dotted(index + 2)
            elif value == "part":
                index = uri(index + 1, value)
            else:
                index = uri(index + 1, value)
                while at(index)[1] == "if":
                    index = dotted(expect(index + 1, "("))
                    if at(index)[1] == "==":
                        if at(index + 1)[0] != "string":
                            raise Unreadable("expected a string after '=='", at(index + 1)[2])
                        index += 2
                    index = uri(expect(index, ")"), value)
                if value == "import" and at(index)[1] in {"deferred", "as"}:
                    index = name(expect(index + (at(index)[1] == "deferred"), "as"))
                while at(index)[1] in {"show", "hide"}:
                    index = name(index + 1)
                    while at(index)[1] == ",":
                        index = name(index + 1)
            index = expect(index, ";")
    except Unreadable as error:
        return [*found, ("error", *error.args)]


def _dart_area(relative: Path) -> str:
    return relative.parts[0] if len(relative.parts) > 1 else relative.stem


def dart_area_edges(root: Path) -> tuple[set[tuple[str, str]], list[str]]:
    source, library = root / DART_GRAPH[1], root / "liquid/app/lib"
    edges, problems = set(), []
    for file in sorted(library.rglob("*.dart")):
        within, where = file.relative_to(library).as_posix(), file.relative_to(root).as_posix()
        if DART_GENERATED.search(within.removeprefix("src/")):
            continue
        me = _dart_area(file.relative_to(source)) if file.is_relative_to(source) else None
        for directive, uri, line in dart_directives(file.read_text(encoding="utf-8")):
            if directive == "error":
                problems.append(f"{where}:{line}: {uri}")
                continue
            package = PACKAGE_URI.fullmatch(uri or "")
            if package and {".", ".."} & set(package[2].split("/")):
                package = None
            owner, reason = EXCLUSIVE_DART_PACKAGES.get(package[1] if package else None, (None, None))
            if owner and within != owner:
                problems.append(f"{where}:{line}: only {owner} uses {package[1]}: {reason}")
            elif owner and directive == "export":
                problems.append(f"{where}:{line}: {owner} passes on {package[1]}: {reason}")
            if DART_URI.fullmatch(uri or "") or (package and package[1] != "liquid"):
                continue
            base, path = (library, package[2]) if package else (file.parent, uri or "")
            steps = [{"..": -1, ".": 0}.get(part, 1) for part in path.split("/")]
            depths = accumulate(steps, initial=len(base.relative_to(library).parts))
            if not LOCAL_PATH.fullmatch(path) or min(depths) < 0:
                problems.append(f"{where}:{line}: {URI_RULE.format(directive)}")
                continue
            target = Path(os.path.normpath(base / path))
            if me is None or not target.is_relative_to(source):
                continue
            area = _dart_area(target.relative_to(source))
            if directive == "part" and area != me:
                problems.append(f"{where}:{line}: part {uri} lies outside the {me} area")
            elif area != me:
                edges.add((me, area))
    return edges, problems


def cyclic_edges(edges: set[tuple[str, str]]) -> set[tuple[str, str]]:
    targets: dict[str, set[str]] = {}
    for source, target in edges:
        targets.setdefault(source, set()).add(target)
    reach: dict[str, set[str]] = {}
    for start in targets:
        seen, stack = set(), [start]
        while stack:
            for target in targets.get(stack.pop(), ()):
                if target not in seen:
                    seen.add(target)
                    stack.append(target)
        reach[start] = seen
    return {(source, target) for source, target in edges if source in reach.get(target, ())}


def crate_edges(root: Path) -> tuple[set[tuple[str, str]], dict[str, set[str]], list[str]]:
    run = subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--no-deps", "--offline", "--locked"],
        cwd=root, capture_output=True, text=True,
    )
    if run.returncode != 0:
        return set(), {}, [f"cargo metadata failed: {run.stderr.strip()}"]
    metadata = json.loads(run.stdout)
    members = [package for package in metadata["packages"] if package["id"] in metadata["workspace_members"]]
    names = {package["name"] for package in members}
    edges, users = set(), {}
    for package in members:
        for dependency in package["dependencies"]:
            if dependency["kind"] == "dev":
                continue
            if dependency["name"] in names and dependency["source"] is None:
                edges.add((package["name"], dependency["name"]))
            users.setdefault(dependency["name"], set()).add(package["name"])
    return edges, users, []


def documented_crate_edges(root: Path) -> tuple[set[tuple[str, str]], list[str]]:
    text = (root / CRATE_MAP).read_text(encoding="utf-8")
    block = re.search(r"## Rust workspace crates.*?```mermaid\n(.*?)```", text, re.S)
    if block is None:
        return set(), [f"{CRATE_MAP}: no mermaid crate graph under 'Rust workspace crates'"]
    first = text.count("\n", 0, block.start(1)) + 1
    labels, raw, problems = {}, [], []
    node = r"(\w+)(?:\[([\w-]+)\])?"
    for offset, line in enumerate(block[1].splitlines() or [""]):
        where = f"{CRATE_MAP}:{first + offset}"
        if (offset == 0) != (line.strip() == "flowchart TD"):
            problems.append(f"{where}: the graph starts with exactly one 'flowchart TD' line")
            continue
        if offset == 0:
            continue
        match = re.fullmatch(rf"\s*{node}\s*-->\s*{node}\s*", line)
        if match is None:
            problems.append(f"{where}: write one 'A[crate] --> B[crate]' edge per line")
            continue
        for identifier, label in ((match[1], match[2]), (match[3], match[4])):
            if label and labels.setdefault(identifier, label) != label:
                problems.append(f"{where}: {identifier} has two labels")
        raw.append((where, match[1], match[3]))
    edges = set()
    for where, source, target in raw:
        if source in labels and target in labels:
            edges.add((labels[source], labels[target]))
        else:
            problems.append(f"{where}: every node needs a [crate] label")
    return edges, problems


def baseline(root: Path) -> set[str]:
    path = root / BASELINE
    return set(path.read_text(encoding="utf-8").splitlines()) - {""} if path.exists() else set()


def base_baseline(root: Path) -> tuple[set[str] | None, list[str]]:
    reference = os.environ.get("MODULE_BOUNDARIES_BASE", BASE_REF)

    def git(*arguments: str) -> subprocess.CompletedProcess[str]:
        return subprocess.run(["git", *arguments], cwd=root, capture_output=True, text=True)

    merge_base = git("merge-base", "HEAD", reference)
    if merge_base.returncode != 0:
        return None, [f"no merge base with {reference}; fetch it or set MODULE_BOUNDARIES_BASE"]
    commit = merge_base.stdout.strip()
    listed = git("ls-tree", "--name-only", commit, "--", BASELINE, CHECKER)
    if listed.returncode != 0:
        return None, [f"cannot list {BASELINE} at {commit}: {listed.stderr.strip()}"]
    present = set(listed.stdout.splitlines())
    if not present:
        return None, []
    if BASELINE not in present:
        return None, [f"{BASELINE} is missing at {commit} although {CHECKER} exists there"]
    shown = git("show", f"{commit}:{BASELINE}")
    if shown.returncode != 0:
        return None, [f"cannot read {BASELINE} at {commit}: {shown.stderr.strip()}"]
    return set(shown.stdout.splitlines()) - {""}, []


def scan(root: Path) -> dict:
    actual, users, problems = crate_edges(root)
    edges, dart_problems = dart_area_edges(root)
    return {"crates": actual, "users": users, "problems": problems + dart_problems, "dart": edges}


def cycles(found: dict) -> set[str]:
    return {f"{DART_GRAPH[0]}: {a} -> {b}" for a, b in cyclic_edges(found["dart"])}


def problems(root: Path, base: set[str] | None = None, found: dict | None = None) -> list[str]:
    found = scan(root) if found is None else found
    actual, result = found["crates"], list(found["problems"])
    documented, diagram = documented_crate_edges(root)
    result += diagram
    result += [f"crate edge {a} -> {b} is missing from {CRATE_MAP}" for a, b in sorted(actual - documented)]
    result += [f"{CRATE_MAP} shows {a} -> {b}, which no manifest has" for a, b in sorted(documented - actual)]
    for source_rule, target_rule, reason in FORBIDDEN_CRATE_EDGES:
        result += [
            f"crate edge {a} -> {b} is forbidden: {reason}"
            for a, b in sorted(actual)
            if re.fullmatch(source_rule, a) and re.fullmatch(target_rule, b)
        ]
    for dependency, (owners, reason) in EXCLUSIVE_DEPENDENCIES.items():
        result += [
            f"{user} depends on {dependency}, which only {', '.join(sorted(owners))} may use: {reason}"
            for user in sorted(found["users"].get(dependency, set()) - owners)
        ]
    for sources, targets, reason in FORBIDDEN_DART_EDGES:
        result += [
            f"{DART_GRAPH[0]}: {a} -> {b} is forbidden: {reason}"
            for a, b in sorted(found["dart"])
            if a in sources and b in targets
        ]
    current, allowed = cycles(found), baseline(root)
    result += [f"new cyclic dependency {edge}" for edge in sorted(current - allowed)]
    result += [
        f"fixed cyclic dependency {edge}: run with --prune to drop it from {BASELINE}"
        for edge in sorted(allowed - current)
    ]
    if base is not None:
        result += [f"{BASELINE} gained {edge}; it may only shrink" for edge in sorted(allowed - base)]
    return result


def _brace_end(text: str, start: int) -> int:
    depth = 0
    for index in range(start, len(text)):
        depth += {"{": 1, "}": -1}.get(text[index], 0)
        if depth == 0:
            return index + 1
    return len(text)


def functions(text: str) -> list[tuple[int, int, str]]:
    found = []
    declaration = re.compile(r"^[ \t]*(\w[\w<>?,\[\]. ]*?)[ \t]+(?:get[ \t]+)?([A-Za-z_]\w*)[ \t]*(?=[(=])", re.M)
    for match in declaration.finditer(text):
        name = match[2]
        if {match[1].split()[0], name} & NOT_DECLARATIONS:
            continue
        position = match.end()
        if text[position] == "(":
            depth = 0
            for position in range(position, len(text)):
                depth += {"(": 1, ")": -1}.get(text[position], 0)
                if depth == 0:
                    break
            position += 1
        body = re.compile(r"\s*(?:async\*?|sync\*)?\s*(\{|=>)").match(text, position)
        if body is None:
            continue
        if body[1] == "{":
            found.append((match.start(), _brace_end(text, body.end() - 1), name))
            continue
        depth, index = 0, body.end()
        while index < len(text) and depth >= 0 and not (text[index] in ";," and depth == 0):
            depth += {"(": 1, "[": 1, "{": 1, ")": -1, "]": -1, "}": -1}.get(text[index], 0)
            index += 1
        if index < len(text) and text[index] == ";":
            found.append((match.start(), index + 1, name))
    return found


def oversized(root: Path) -> tuple[list[tuple[int, str]], list[tuple[int, str]]]:
    files, long = [], []
    source = root / DART_GRAPH[1]
    for file in sorted(source.rglob("*.dart")):
        if DART_GENERATED.search(file.relative_to(source).as_posix()):
            continue
        relative, text = file.relative_to(root).as_posix(), blank(file.read_text(encoding="utf-8"))
        if (lines := len(text.splitlines())) > FILE_LINES:
            files.append((lines, relative))
        for start, end, name in functions(text):
            if (lines := len(text[start:end].splitlines())) > FUNCTION_LINES:
                long.append((lines, f"{relative}:{text.count(chr(10), 0, start) + 1} {name}"))
    return sorted(files, key=_ranked), sorted(long, key=_ranked)


def _ranked(entry: tuple[int, str]) -> tuple[int, str]:
    return -entry[0], entry[1]


def report(root: Path, found: dict) -> list[str]:
    edges = found["dart"]
    fan_out = sorted(Counter(source for source, _ in edges).items(), key=lambda item: _ranked(item[::-1]))
    top = ", ".join(f"{name} {count}" for name, count in fan_out[:5])
    lines = [f"{DART_GRAPH[0]}: {len(edges)} edges, {len(cyclic_edges(edges))} cyclic; widest fan-out: {top}"]
    files, long = oversized(root)
    lines.append(f"Dart files over {FILE_LINES} lines: {len(files)}")
    lines += [f"  {count} {name}" for count, name in files]
    lines.append(f"Dart functions over {FUNCTION_LINES} lines: {len(long)}")
    lines += [f"  {count} {name}" for count, name in long]
    return lines


def main(arguments: list[str], root: Path = ROOT) -> int:
    found = scan(root)
    if "--prune" in arguments:
        kept = sorted(baseline(root) & cycles(found))
        (root / BASELINE).write_text("".join(f"{edge}\n" for edge in kept), encoding="utf-8")
    if "--report" in arguments:
        print("\n".join(report(root, found)))
    base, result = base_baseline(root)
    result += problems(root, base, found)
    print("\n".join(result))
    return 1 if result else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
