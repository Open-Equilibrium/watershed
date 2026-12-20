import bisect
import os
import re
import subprocess
import sys
import tomllib
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
CRATE_MAP = "docs/architecture.md"
BASELINE = "scripts/module_cycles.txt"
BASE_REF = "origin/main"
FORBIDDEN_CRATE_EDGES = (
    (r"meta-harness-.*", r"liquid.*", "Meta-Harness works without Liquid (VISION.md, ADR-0215)"),
    (r"liquid-app-runtime", r"liquid.*", "the App runtime depends on no Liquid crate (rule 16)"),
    (r"liquid-cli", r"(?!liquid-channel$).*", "liq is a thin client of liquid-channel (ADR-0346)"),
    (r"liquid-(core|storage|channel)", r"liquid_bridge", "no core crate depends on the bridge"),
)
EXCLUSIVE_DEPENDENCIES = {
    "flutter_rust_bridge": ({"liquid_bridge"}, "ADR-0216"),
    "rquickjs": ({"liquid-app-runtime"}, "App code runs only in the App worker"),
    "rusqlite": ({"liquid-storage", "meta-harness-core"}, "SQL stays in the storage crates"),
}
RUST_GRAPHS = {
    "meta-harness-core": ("meta-harness/meta-harness-core/src", ()),
    "liquid-core": ("liquid/liquid-core/src", ()),
    "liquid_bridge": ("liquid/liquid-bridge/src", ("api",)),
}
GENERATED_MODULES = {"frb_generated"}
DART_GRAPH = ("liquid-app", "liquid/app/lib/src")
DART_GENERATED = re.compile(r"^rust/|\.g\.dart$")
SHARED_UI = {
    "controls", "format", "highlight", "menu", "random_hex", "settings_file", "shortcuts", "text", "theme"
}
FORBIDDEN_DART_EDGES = ((SHARED_UI, {"rust"}, "shared UI does not use the generated bindings"),)
FILE_LINES = 1000
FUNCTION_LINES = 100
NOT_DECLARATIONS = {
    "assert", "await", "case", "catch", "const", "else", "final", "for", "if", "in", "is", "new",
    "return", "switch", "throw", "var", "when", "while", "yield",
}

RUST_TOKEN = re.compile(
    r"(?P<space>\s+)|(?P<line>//[^\n]*)|(?P<block>/\*)"
    r"|(?P<raw>(?<!\w)[bc]?r#*\")|(?P<string>(?<!\w)[bc]?\")"
    r"|(?P<char>b?'(?:\\(?:x[0-9a-fA-F]{2}|u\{[0-9a-fA-F]{1,6}\}|.)|[^\\'\n])')"
    r"|(?P<lifetime>'\w+)|(?P<ident>r#\w+|[A-Za-z_]\w*)|(?P<number>\d\w*)"
    r"|(?P<path>::)|(?P<punct>\S)",
    re.S,
)
DART_TOKEN = re.compile(
    r"(?P<space>\s+)|(?P<line>//[^\n]*)|(?P<block>/\*)"
    r"|(?P<string>(?<![\w$])r?(?:'''|\"\"\"|'|\"))|(?P<ident>[A-Za-z_$][\w$]*)"
    r"|(?P<number>\d\w*)|(?P<punct>\S)",
    re.S,
)
INERT = {"line", "block", "string", "raw", "char"}
PAIRS = {"(": ")", "[": "]", "{": "}"}


def _block_end(text: str, start: int) -> int:
    depth = 0
    for marker in re.finditer(r"/\*|\*/", text[start:]):
        depth += 1 if marker[0] == "/*" else -1
        if depth == 0:
            return start + marker.end()
    return len(text)


def _dart_string_end(text: str, opening: str, position: int) -> int:
    quote = opening.lstrip("r")
    if opening.startswith("r"):
        end = text.find(quote, position)
        return len(text) if end < 0 else end + len(quote)
    while position < len(text):
        if text.startswith(quote, position):
            return position + len(quote)
        if text[position] == "\\":
            position += 2
        elif text.startswith("${", position):
            depth = 1
            for kind, start, end in lex(text, DART_TOKEN, position + 2):
                if kind == "punct" and text[start] in "{}":
                    depth += 1 if text[start] == "{" else -1
                position = end
                if depth == 0:
                    break
        elif text[position] == "\n" and len(quote) == 1:
            return position
        else:
            position += 1
    return position


def lex(text: str, grammar: re.Pattern[str], position: int = 0):
    while match := grammar.match(text, position):
        kind, end = match.lastgroup, match.end()
        if kind == "block":
            end = _block_end(text, match.start())
        elif kind == "raw":
            closing = '"' + match[0].split("r", 1)[1][:-1]
            found = text.find(closing, end)
            end = len(text) if found < 0 else found + len(closing)
        elif kind == "string" and grammar is RUST_TOKEN:
            while end < len(text) and text[end] != '"':
                end += 2 if text[end] == "\\" else 1
            end += 1
        elif kind == "string":
            end = _dart_string_end(text, match[0], end)
        yield kind, match.start(), end
        position = end


def blank(text: str, grammar: re.Pattern[str]) -> str:
    parts, last = [], 0
    for kind, start, end in lex(text, grammar):
        if kind in INERT:
            parts += [text[last:start], re.sub(r"[^\n]", " ", text[start:end])]
            last = end
    return "".join(parts) + text[last:]


def _closing(tokens: list[tuple[str, int]], index: int) -> int:
    expected = []
    while index < len(tokens):
        token = tokens[index][0]
        if token in PAIRS:
            expected.append(PAIRS[token])
        elif expected and token == expected[-1]:
            expected.pop()
            if not expected:
                return index + 1
        index += 1
    return index


def _item_end(tokens: list[tuple[str, int]], index: int) -> int:
    while index < len(tokens):
        token = tokens[index][0]
        if token == "{":
            return _closing(tokens, index)
        if token == ";":
            return index + 1
        index = _closing(tokens, index) if token in PAIRS else index + 1
    return index


def _use_tree(tokens, index: int, prefix: list[str], out: list) -> int:
    path = list(prefix)
    while index < len(tokens):
        token = tokens[index][0]
        if token == "{":
            end = _closing(tokens, index)
            index += 1
            while index < end - 1:
                index = _use_tree(tokens, index, path, out)
                index += tokens[index][0] == ","
            return end
        if token == "*":
            out.append((path, "*"))
            return index + 1
        if token in {"::", "$"}:
            index += 1
            continue
        if not re.fullmatch(r"\w+", token):
            break
        path.append(token)
        index += 1
        if index >= len(tokens) or tokens[index][0] != "::":
            break
    if path and path[-1] == "self":
        path = path[:-1]
    name = path[-1] if path else "self"
    if index + 1 < len(tokens) and tokens[index][0] == "as":
        name, index = tokens[index + 1][0], index + 2
    out.append((path, name))
    return index


class RustFile:
    def __init__(self, path: Path, module: list[str], folder: Path) -> None:
        self.path = path
        self.children: dict[tuple[str, ...], dict[str, Path | None]] = {tuple(module): {}}
        self.references: list[tuple[list[str], list[str], int]] = []
        self.uses: list[tuple[list[str], list[str], str, int]] = []
        self.problems: list[str] = []
        text = path.read_text(encoding="utf-8")
        breaks = [match.start() for match in re.finditer("\n", text)]
        tokens = [
            (text[start:end], bisect.bisect(breaks, start) + 1)
            for kind, start, end in lex(text, RUST_TOKEN)
            if kind in {"ident", "path", "punct"}
        ]
        self._scan(tokens, 0, len(tokens), list(module), folder)

    def _scan(self, tokens, index: int, end: int, scope: list[str], folder: Path) -> None:
        attributes: list[str] = []
        while index < end:
            token, line = tokens[index]
            following = tokens[index + 1][0] if index + 1 < end else ""
            if token == "#" and following in {"[", "!"}:
                close = _closing(tokens, index + 1 + (following == "!"))
                text = "".join(value for value, _ in tokens[index + 1 : close])
                if text.startswith("[path"):
                    self.problems.append(f"{self.path}:{line}: #[path] modules are not supported")
                attributes.append(text)
                index = close
                continue
            if "[cfg(test)]" in attributes:
                attributes = []
                index = _item_end(tokens, index)
                continue
            attributes = []
            if token == "stringify" and following == "!":
                index = _closing(tokens, index + 2)
            elif token == "mod" and re.fullmatch(r"\w+", following) and index + 2 < end:
                name, after = following, tokens[index + 2][0]
                children = self.children.setdefault(tuple(scope), {})
                index += 3
                if after == ";":
                    children[name] = folder
                elif after == "{":
                    children[name] = None
                    close = _closing(tokens, index - 1)
                    self.children.setdefault((*scope, name), {})
                    self._scan(tokens, index, close - 1, [*scope, name], folder / name)
                    index = close
            elif token == "use":
                found: list[tuple[list[str], str]] = []
                index = _use_tree(tokens, index + 1, [], found)
                self.uses += [(scope, path, name, line) for path, name in found]
            elif re.fullmatch(r"\w+", token) and following == "::" and (index == 0 or tokens[index - 1][0] != "::"):
                path = [token]
                index += 1
                while index + 1 < end and tokens[index][0] == "::" and re.fullmatch(r"\w+", tokens[index + 1][0]):
                    path.append(tokens[index + 1][0])
                    index += 2
                self.references.append((scope, path, line))
            else:
                index += 1


class RustCrate:
    def __init__(self, source: Path, split: tuple[str, ...]) -> None:
        self.split = split
        self.files: list[RustFile] = []
        self.children: dict[tuple[str, ...], dict[str, Path | None]] = {}
        self.problems: list[str] = []
        self._load(source / "lib.rs", [], source)
        self.bindings: dict[tuple[str, ...], dict[str, tuple[list[str], list[str]]]] = {}
        for file in self.files:
            for scope, path, name, _ in file.uses:
                if name != "*" and path:
                    self.bindings.setdefault(tuple(scope), {})[name] = (scope, path)

    def _load(self, path: Path, module: list[str], folder: Path) -> None:
        file = RustFile(path, module, folder)
        self.files.append(file)
        self.problems += file.problems
        for scope, children in file.children.items():
            self.children.setdefault(scope, {}).update(children)
            for name, parent in children.items():
                if parent is None or (not scope and name in GENERATED_MODULES):
                    continue
                candidates = [parent / f"{name}.rs", parent / name / "mod.rs"]
                found = next((candidate for candidate in candidates if candidate.exists()), None)
                if found is None:
                    self.problems.append(f"{path}: module {name} has no file")
                    continue
                self._load(found, [*scope, name], parent / name)

    def resolve(self, scope: list[str], path: list[str], depth: int = 0) -> list[str] | None:
        if not path or depth > 8:
            return None
        head = path[0]
        if head == "crate":
            return path[1:]
        if head in {"super", "self"}:
            base = list(scope)
            while path and path[0] in {"super", "self"}:
                base = base[:-1] if path[0] == "super" else base
                path = path[1:]
            return base + path
        binding = self.bindings.get(tuple(scope), {}).get(head)
        if binding:
            target = self.resolve(*binding, depth + 1)
            return None if target is None else target + path[1:]
        if head in self.children.get(tuple(scope), {}):
            return scope + path
        return None

    def unit(self, path: list[str] | None, depth: int = 0) -> str | None:
        if not path or depth > 8 or path[0] in GENERATED_MODULES:
            return None
        head = path[0]
        if head not in self.children.get((), {}):
            binding = self.bindings.get((), {}).get(head)
            return None if binding is None else self.unit(self.resolve(*binding), depth + 1)
        if head in self.split and len(path) > 1 and path[1] in self.children.get((head,), {}):
            return f"{head}::{path[1]}"
        return head

    def edges(self) -> Counter[tuple[str, str]]:
        found: Counter[tuple[str, str]] = Counter()
        for file in self.files:
            references = list(file.references)
            for scope, path, name, line in file.uses:
                if name == "*" and self.resolve(scope, path) == []:
                    self.problems.append(f"{file.path}:{line}: a glob import of the crate root is not supported")
                references.append((scope, path, line))
            for scope, path, _ in references:
                source, target = self.unit(scope), self.unit(self.resolve(scope, path))
                if source and target and source != target:
                    found[(source, target)] += 1
        return found


def _dart_uri(literal: str) -> str:
    match = re.fullmatch(r"(r?)('''|\"\"\"|'|\")(.*)\2", literal, re.S)
    return "" if match is None or ("$" in match[3] and not match[1]) else match[3]


def dart_directives(text: str) -> list[tuple[str, str, int]]:
    breaks = [match.start() for match in re.finditer("\n", text)]
    stream = (
        (kind, text[start:end], bisect.bisect(breaks, start) + 1)
        for kind, start, end in lex(text, DART_TOKEN)
        if kind not in {"space", "line", "block"}
    )
    tokens: list[tuple[str, str, int]] = []

    def at(index: int) -> tuple[str, str, int]:
        while len(tokens) <= index:
            tokens.append(next(stream, ("end", "", 0)))
        return tokens[index]

    found, index = [], 0
    while True:
        kind, value, line = at(index)
        if value == "@":
            index += 2
            while at(index)[1] == ".":
                index += 2
            if at(index)[1] == "(":
                depth = 0
                while at(index)[0] != "end":
                    depth += {"(": 1, ")": -1}.get(at(index)[1], 0)
                    index += 1
                    if depth == 0:
                        break
            continue
        if kind != "ident" or value not in {"library", "import", "export", "part"}:
            return found
        directive = "part of" if value == "part" and at(index + 1)[1] == "of" else value
        depth, index = 0, index + 1
        while at(index)[1] != ";" and at(index)[0] != "end":
            depth += {"(": 1, ")": -1}.get(at(index)[1], 0)
            if at(index)[0] == "string" and depth == 0 and directive != "part of":
                found.append((directive, _dart_uri(at(index)[1]), line))
            index += 1
        index += 1


def _dart_area(relative: Path) -> str:
    return relative.parts[0] if len(relative.parts) > 1 else relative.stem


def dart_area_edges(source: Path) -> tuple[Counter[tuple[str, str]], list[str]]:
    edges: Counter[tuple[str, str]] = Counter()
    problems = []
    package = source.parent.parent
    for file in sorted(source.rglob("*.dart")):
        relative = file.relative_to(source)
        if DART_GENERATED.search(relative.as_posix()):
            continue
        me = _dart_area(relative)
        for directive, uri, line in dart_directives(file.read_text(encoding="utf-8")):
            if not uri:
                problems.append(f"{file}:{line}: a {directive} needs a plain string URI")
                continue
            if uri.startswith("package:liquid/"):
                target = package / "lib" / uri.removeprefix("package:liquid/")
            elif ":" in uri:
                continue
            else:
                target = file.parent / uri
            try:
                area = _dart_area(Path(os.path.normpath(target)).relative_to(source))
            except ValueError:
                continue
            if directive == "part" and area != me:
                problems.append(f"{file}:{line}: part {uri} lies outside the {me} area")
            elif area != me:
                edges[(me, area)] += 1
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


def _workspace(root: Path) -> dict:
    return tomllib.loads((root / "Cargo.toml").read_text(encoding="utf-8"))["workspace"]


def members(root: Path) -> tuple[list[str], list[str]]:
    listed = _workspace(root).get("members", [])
    patterns = [member for member in listed if re.search(r"[*?\[]", member)]
    problems = [f"Cargo.toml: member pattern {member} is not supported; list each crate" for member in patterns]
    return [member for member in listed if member not in patterns], problems


def manifest_edges(root: Path) -> tuple[set[tuple[str, str]], dict[str, set[str]], list[str]]:
    shared = _workspace(root).get("dependencies", {})
    listed, problems = members(root)
    manifests = [tomllib.loads((root / member / "Cargo.toml").read_text(encoding="utf-8")) for member in listed]
    names = {manifest["package"]["name"] for manifest in manifests}
    edges, users = set(), {}
    kinds = ("dependencies", "build-dependencies")
    for manifest in manifests:
        tables = [manifest.get(kind, {}) for kind in kinds]
        tables += [target.get(kind, {}) for target in manifest.get("target", {}).values() for kind in kinds]
        for table in tables:
            for key, specification in table.items():
                if isinstance(specification, dict) and specification.get("workspace") is True:
                    specification = shared.get(key, {})
                name = specification.get("package", key) if isinstance(specification, dict) else key
                if name in names:
                    edges.add((manifest["package"]["name"], name))
                users.setdefault(name, set()).add(manifest["package"]["name"])
    return edges, users, problems


def documented_crate_edges(root: Path) -> tuple[set[tuple[str, str]], list[str]]:
    text = (root / CRATE_MAP).read_text(encoding="utf-8")
    block = re.search(r"## Rust workspace crates.*?```mermaid\n(.*?)```", text, re.S)
    if block is None:
        return set(), [f"{CRATE_MAP}: no mermaid crate graph under 'Rust workspace crates'"]
    first = text.count("\n", 0, block.start(1)) + 1
    labels, raw, problems = {}, [], []
    node = r"(\w+)(?:\[([\w-]+)\])?"
    for offset, line in enumerate(block[1].splitlines()):
        where = f"{CRATE_MAP}:{first + offset}"
        if line.strip() == "flowchart TD":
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


def graphs(root: Path) -> tuple[dict[str, set[tuple[str, str]]], list[str]]:
    found, problems = {}, []
    for name, (path, split) in RUST_GRAPHS.items():
        crate = RustCrate(root / path, split)
        found[name] = set(crate.edges())
        problems += crate.problems
    edges, unsupported = dart_area_edges(root / DART_GRAPH[1])
    found[DART_GRAPH[0]] = set(edges)
    return found, problems + unsupported


def cycles(found: dict[str, set[tuple[str, str]]]) -> set[str]:
    return {f"{graph}: {a} -> {b}" for graph, edges in found.items() for a, b in cyclic_edges(edges)}


def baseline(root: Path) -> set[str]:
    path = root / BASELINE
    return set(path.read_text(encoding="utf-8").splitlines()) - {""} if path.exists() else set()


def base_baseline(root: Path) -> tuple[set[str] | None, list[str]]:
    reference = os.environ.get("MODULE_BOUNDARIES_BASE", BASE_REF)
    merge_base = subprocess.run(
        ["git", "merge-base", "HEAD", reference], cwd=root, capture_output=True, text=True
    )
    if merge_base.returncode != 0:
        return None, [f"no merge base with {reference}; fetch it or set MODULE_BOUNDARIES_BASE"]
    shown = subprocess.run(
        ["git", "show", f"{merge_base.stdout.strip()}:{BASELINE}"], cwd=root, capture_output=True, text=True
    )
    return (set(shown.stdout.splitlines()) - {""} if shown.returncode == 0 else None), []


def problems(root: Path, base: set[str] | None = None) -> list[str]:
    actual, users, found = manifest_edges(root)
    documented, diagram = documented_crate_edges(root)
    found += diagram
    found += [f"crate edge {a} -> {b} is missing from {CRATE_MAP}" for a, b in sorted(actual - documented)]
    found += [f"{CRATE_MAP} shows {a} -> {b}, which no manifest has" for a, b in sorted(documented - actual)]
    for source_rule, target_rule, reason in FORBIDDEN_CRATE_EDGES:
        found += [
            f"crate edge {a} -> {b} is forbidden: {reason}"
            for a, b in sorted(actual)
            if re.fullmatch(source_rule, a) and re.fullmatch(target_rule, b)
        ]
    for dependency, (owners, reason) in EXCLUSIVE_DEPENDENCIES.items():
        found += [
            f"{user} depends on {dependency}, which only {', '.join(sorted(owners))} may use: {reason}"
            for user in sorted(users.get(dependency, set()) - owners)
        ]
    module_graphs, unsupported = graphs(root)
    found += unsupported
    for sources, targets, reason in FORBIDDEN_DART_EDGES:
        found += [
            f"{DART_GRAPH[0]}: {a} -> {b} is forbidden: {reason}"
            for a, b in sorted(module_graphs[DART_GRAPH[0]])
            if a in sources and b in targets
        ]
    current, allowed = cycles(module_graphs), baseline(root)
    found += [f"new cyclic dependency {edge}" for edge in sorted(current - allowed)]
    found += [
        f"fixed cyclic dependency {edge}: run with --prune to drop it from {BASELINE}"
        for edge in sorted(allowed - current)
    ]
    if base is not None:
        found += [f"{BASELINE} gained {edge}; it may only shrink" for edge in sorted(allowed - base)]
    return found


def _brace_end(text: str, start: int) -> int:
    depth = 0
    for index in range(start, len(text)):
        depth += {"{": 1, "}": -1}.get(text[index], 0)
        if depth == 0:
            return index + 1
    return len(text)


def _functions(text: str, suffix: str) -> list[tuple[int, int, str]]:
    found = []
    if suffix == ".rs":
        for match in re.finditer(r"\bfn\s+(\w+)", text):
            body = re.compile(r"[{;]").search(text, match.end())
            if body and body[0] == "{":
                found.append((match.start(), _brace_end(text, body.start()), match[1]))
        return found
    declaration = re.compile(r"^[ \t]*(\w[\w<>?,\[\]. ]*?)[ \t]+(?:get[ \t]+)?([A-Za-z_]\w*)[ \t]*(?=[(=])", re.M)
    for match in declaration.finditer(text):
        kind, name = match[1].split(), match[2]
        if not kind or {kind[0], name} & NOT_DECLARATIONS:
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
    files, functions = [], []
    sources = [(root / member / "src", ".rs", RUST_TOKEN) for member in members(root)[0]]
    sources.append((root / DART_GRAPH[1], ".dart", DART_TOKEN))
    for source, suffix, grammar in sources:
        for file in sorted(source.rglob(f"*{suffix}")):
            relative = file.relative_to(root).as_posix()
            inner = file.relative_to(source).as_posix()
            if re.search(r"(^|/)tests?(/|\.rs$)|frb_generated", inner) or DART_GENERATED.search(inner):
                continue
            text = blank(file.read_text(encoding="utf-8"), grammar)
            while match := re.search(r"#\[cfg\(test\)\]\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+\w+\s*\{", text):
                text = text[: match.start()] + text[_brace_end(text, match.end() - 1) :]
            if (lines := len(text.splitlines())) > FILE_LINES:
                files.append((lines, relative))
            for start, end, name in _functions(text, suffix):
                if (lines := len(text[start:end].splitlines())) > FUNCTION_LINES:
                    functions.append((lines, f"{relative}:{text.count(chr(10), 0, start) + 1} {name}"))
    return sorted(files, key=_ranked), sorted(functions, key=_ranked)


def _ranked(entry: tuple[int, str]) -> tuple[int, str]:
    return -entry[0], entry[1]


def report(root: Path) -> list[str]:
    lines = []
    for graph, edges in graphs(root)[0].items():
        fan_out = sorted(Counter(source for source, _ in edges).items(), key=lambda item: _ranked(item[::-1]))
        top = ", ".join(f"{name} {count}" for name, count in fan_out[:5])
        lines.append(f"{graph}: {len(edges)} edges, {len(cyclic_edges(edges))} cyclic; widest fan-out: {top}")
    files, functions = oversized(root)
    lines.append(f"files over {FILE_LINES} lines: {len(files)}")
    lines += [f"  {count} {name}" for count, name in files]
    lines.append(f"functions over {FUNCTION_LINES} lines: {len(functions)}")
    lines += [f"  {count} {name}" for count, name in functions]
    return lines


def main(arguments: list[str], root: Path = ROOT) -> int:
    if "--prune" in arguments:
        kept = sorted(baseline(root) & cycles(graphs(root)[0]))
        (root / BASELINE).write_text("".join(f"{edge}\n" for edge in kept), encoding="utf-8")
    if "--report" in arguments:
        print("\n".join(report(root)))
    base, found = base_baseline(root)
    found += problems(root, base)
    print("\n".join(found))
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
