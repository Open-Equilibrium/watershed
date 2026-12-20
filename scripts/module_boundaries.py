import re
import sys
import tomllib
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
CRATE_MAP = "docs/architecture.md"
BASELINE = "scripts/module_cycles.txt"
EXCLUSIVE_DEPENDENCIES = {
    "flutter_rust_bridge": {"liquid_bridge"},
    "rquickjs": {"liquid-app-runtime"},
    "rusqlite": {"liquid-storage", "meta-harness-core"},
}
RUST_GRAPHS = {
    "meta-harness-core": ("meta-harness/meta-harness-core/src", ()),
    "liquid-core": ("liquid/liquid-core/src", ()),
    "liquid_bridge": ("liquid/liquid-bridge/src", ("api",)),
}
DART_GRAPH = ("liquid-app", "liquid/app/lib/src")
FILE_LINES = 1000
FUNCTION_LINES = 100

RUST_LITERAL = re.compile(
    r'(?<!\w)[bc]?r(#*)".*?"\1|(?<!\w)[bc]?"(?:\\.|[^"\\])*"|\'(?:\\.|[^\\\'\n])\'', re.S
)
DART_LITERAL = re.compile(
    r"r'''.*?'''|r\"\"\".*?\"\"\"|'''(?:\\.|.)*?'''|\"\"\"(?:\\.|.)*?\"\"\""
    r"|r'[^'\n]*'|r\"[^\"\n]*\"|'(?:\\.|[^'\\\n])*'|\"(?:\\.|[^\"\\\n])*\"",
    re.S,
)
RUST_FUNCTION = r"\bfn\s+(\w+)"
DART_FUNCTION = r"^[ \t]*([\w<>?,\[\]. ]+?)\s+(\w+)\s*(?=\()"
TEST_MODULE = re.compile(r"#\[cfg\(test\)\]\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+\w+\s*\{")
DART_KEYWORDS = {"if", "for", "while", "switch", "catch", "return", "await", "throw", "else", "new"}


def _closing(text: str, start: int, opening: str, closing: str) -> int:
    depth = 0
    for index in range(start, len(text)):
        if text[index] == opening:
            depth += 1
        elif text[index] == closing:
            depth -= 1
            if depth == 0:
                return index + 1
    return len(text)


def rust_logic(text: str) -> str:
    text = RUST_LITERAL.sub('""', text)
    while match := TEST_MODULE.search(text):
        text = text[: match.start()] + text[_closing(text, match.end() - 1, "{", "}") :]
    return text


def _use_tree(text: str, start: int, prefix: list[str], found: list[list[str]]) -> None:
    path = list(prefix)
    for match in re.finditer(r"\s*(\w+|\{|::|\*)", text[start:]):
        token = match[1]
        if token == "{":
            end = _closing(text, start + match.start(1), "{", "}")
            depth, part_start = 0, start + match.end(1)
            for index in range(part_start, end):
                character = text[index]
                depth += {"{": 1, "}": -1}.get(character, 0)
                if depth < 0 or (character == "," and depth == 0):
                    _use_tree(text[:index], part_start, path, found)
                    part_start = index + 1
            return
        if token != "::":
            if token == "*":
                break
            path.append(token)
            if not text[start + match.end(1) :].lstrip().startswith("::"):
                break
    found.append(path)


def _module_path(relative: Path) -> list[str]:
    parts = [*relative.parts[:-1], relative.stem]
    return parts[:-1] if parts[-1] in {"mod", "lib", "main"} else parts


def _unit(path: list[str], modules: dict[str, set[str]], exports: dict[str, str]) -> str | None:
    if not path:
        return None
    head = path[0]
    if head not in modules:
        return exports.get(head)
    if len(path) > 1 and path[1] in modules[head]:
        return f"{head}::{path[1]}"
    return head


def rust_module_edges(source: Path, split: tuple[str, ...]) -> Counter[tuple[str, str]]:
    library = rust_logic((source / "lib.rs").read_text(encoding="utf-8"))
    modules = {
        name: {path.stem for path in (source / name).glob("*.rs") if path.stem != "mod"}
        if name in split
        else set()
        for name in re.findall(r"^\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+(\w+)\s*;", library, re.M)
    }
    exports = {}
    for match in re.finditer(r"pub use (\w+)::([^;]*);", library):
        for name in re.findall(r"\w+", re.sub(r"\w+::", "", match[2])):
            exports.setdefault(name, match[1])
    edges: Counter[tuple[str, str]] = Counter()
    for file in sorted(source.rglob("*.rs")):
        relative = file.relative_to(source)
        if "tests" in relative.parts[:-1] or file.stem in {"tests", "frb_generated"}:
            continue
        own = _module_path(relative)
        me = _unit(own, modules, {})
        if me is None:
            continue
        text = rust_logic(file.read_text(encoding="utf-8"))
        found: list[list[str]] = []
        for match in re.finditer(r"(?<![\w:])((?:crate|super|self)(?:::(?:super|self))*)::", text):
            base = list(own)
            for step in match[1].split("::"):
                base = [] if step == "crate" else base[:-1] if step == "super" else base
            _use_tree(text, match.end(), base, found)
        for path in found:
            target = _unit(path, modules, exports)
            if target and target != me:
                edges[(me, target)] += 1
    return edges


def _dart_area(relative: Path) -> str:
    return relative.parts[0] if len(relative.parts) > 1 else relative.stem


def dart_area_edges(source: Path) -> Counter[tuple[str, str]]:
    edges: Counter[tuple[str, str]] = Counter()
    package = source.parent.parent
    for file in sorted(source.rglob("*.dart")):
        me = _dart_area(file.relative_to(source))
        if me == "rust":
            continue
        text = file.read_text(encoding="utf-8")
        for uri in re.findall(r"^(?:import|export)\s+'([^']+)'", text, re.M):
            if uri.startswith("package:liquid/"):
                target = package / "lib" / uri.removeprefix("package:liquid/")
            elif ":" in uri:
                continue
            else:
                target = (file.parent / uri).resolve()
            try:
                area = _dart_area(target.resolve().relative_to(source.resolve()))
            except ValueError:
                continue
            if area != me:
                edges[(me, area)] += 1
    return edges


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


def members(root: Path) -> list[str]:
    return tomllib.loads((root / "Cargo.toml").read_text(encoding="utf-8"))["workspace"]["members"]


def manifest_edges(root: Path) -> tuple[set[tuple[str, str]], dict[str, set[str]]]:
    manifests = [
        tomllib.loads((root / member / "Cargo.toml").read_text(encoding="utf-8"))
        for member in members(root)
    ]
    names = {manifest["package"]["name"] for manifest in manifests}
    edges, users = set(), {}
    for manifest in manifests:
        tables = [manifest.get(kind, {}) for kind in ("dependencies", "build-dependencies")]
        for target in manifest.get("target", {}).values():
            tables += [target.get(kind, {}) for kind in ("dependencies", "build-dependencies")]
        for table in tables:
            for key, specification in table.items():
                name = specification.get("package", key) if isinstance(specification, dict) else key
                if name in names:
                    edges.add((manifest["package"]["name"], name))
                users.setdefault(name, set()).add(manifest["package"]["name"])
    return edges, users


def documented_crate_edges(root: Path) -> set[tuple[str, str]]:
    text = (root / CRATE_MAP).read_text(encoding="utf-8")
    block = re.search(r"## Rust workspace crates.*?```mermaid\n(.*?)```", text, re.S)
    if block is None:
        return set()
    labels = dict(re.findall(r"(\w+)\[([^\]]+)\]", block[1]))
    return {
        (labels[source], labels[target])
        for source, target in re.findall(r"(\w+)(?:\[[^\]]*\])?\s*-->\s*(\w+)", block[1])
    }


def graphs(root: Path) -> dict[str, set[tuple[str, str]]]:
    found = {
        name: set(rust_module_edges(root / path, split))
        for name, (path, split) in RUST_GRAPHS.items()
    }
    found[DART_GRAPH[0]] = set(dart_area_edges(root / DART_GRAPH[1]))
    return found


def cycles(root: Path) -> set[str]:
    return {
        f"{graph}: {a} -> {b}"
        for graph, edges in graphs(root).items()
        for a, b in cyclic_edges(edges)
    }


def baseline(root: Path) -> set[str]:
    path = root / BASELINE
    return set(path.read_text(encoding="utf-8").splitlines()) - {""} if path.exists() else set()


def problems(root: Path) -> list[str]:
    found = []
    actual, users = manifest_edges(root)
    documented = documented_crate_edges(root)
    found += [
        f"crate edge {a} -> {b} is missing from {CRATE_MAP}" for a, b in sorted(actual - documented)
    ]
    found += [
        f"{CRATE_MAP} shows crate edge {a} -> {b}, which no manifest has"
        for a, b in sorted(documented - actual)
    ]
    for dependency, owners in EXCLUSIVE_DEPENDENCIES.items():
        found += [
            f"{user} depends on {dependency}, which only {', '.join(sorted(owners))} may use"
            for user in sorted(users.get(dependency, set()) - owners)
        ]
    current, allowed = cycles(root), baseline(root)
    found += [f"new cyclic dependency {edge}" for edge in sorted(current - allowed)]
    found += [
        f"fixed cyclic dependency {edge}: run with --prune to drop it from {BASELINE}"
        for edge in sorted(allowed - current)
    ]
    return found


def oversized(root: Path) -> tuple[list[tuple[int, str]], list[tuple[int, str]]]:
    files, functions = [], []
    sources = [(root / member / "src", ".rs") for member in members(root)]
    sources.append((root / DART_GRAPH[1], ".dart"))
    for source, suffix in sources:
        for file in sorted(source.rglob(f"*{suffix}")):
            relative = file.relative_to(root).as_posix()
            if re.search(r"(^|/)tests?(/|\.rs$)|frb_generated|/lib/src/rust/|\.g\.dart$", relative):
                continue
            raw = file.read_text(encoding="utf-8")
            text = rust_logic(raw) if suffix == ".rs" else DART_LITERAL.sub("''", raw)
            if (lines := text.count("\n")) > FILE_LINES:
                files.append((lines, relative))
            pattern = RUST_FUNCTION if suffix == ".rs" else DART_FUNCTION
            for match in re.finditer(pattern, text, re.M):
                name = match[match.lastindex]
                if suffix == ".dart" and {*match[1].split()[:1], name} & DART_KEYWORDS:
                    continue
                if suffix == ".rs":
                    body = re.compile(r"[{;]").search(text, match.end())
                else:
                    after = _closing(text, match.end(), "(", ")")
                    body = re.compile(r"\s*(?:async\*?|sync\*)?\s*\{").match(text, after)
                if body is None or body[0].strip()[-1] != "{":
                    continue
                end = _closing(text, body.end() - 1, "{", "}")
                if (lines := text.count("\n", match.start(), end) + 1) > FUNCTION_LINES:
                    line = text.count("\n", 0, match.start()) + 1
                    functions.append((lines, f"{relative}:{line} {name}"))
    return sorted(files, reverse=True), sorted(functions, reverse=True)


def report(root: Path) -> list[str]:
    lines = []
    for graph, edges in graphs(root).items():
        fan_out = Counter(source for source, _ in edges)
        top = ", ".join(f"{name} {count}" for name, count in fan_out.most_common(5))
        cyclic = len(cyclic_edges(edges))
        lines.append(f"{graph}: {len(edges)} edges, {cyclic} cyclic; widest fan-out: {top}")
    files, functions = oversized(root)
    lines.append(f"files over {FILE_LINES} lines: {len(files)}")
    lines += [f"  {count} {name}" for count, name in files]
    lines.append(f"functions over {FUNCTION_LINES} lines: {len(functions)}")
    lines += [f"  {count} {name}" for count, name in functions]
    return lines


def main(arguments: list[str]) -> int:
    if "--prune" in arguments:
        kept = sorted(baseline(ROOT) & cycles(ROOT))
        (ROOT / BASELINE).write_text("".join(f"{edge}\n" for edge in kept), encoding="utf-8")
    if "--report" in arguments:
        print("\n".join(report(ROOT)))
    found = problems(ROOT)
    print("\n".join(found))
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
