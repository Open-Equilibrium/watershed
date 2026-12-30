import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
BRIDGE_API = "liquid/liquid-bridge/src/api/"
APP = "liquid/app/lib/"
GENERATED = "liquid/app/lib/src/rust/"
RUST_TESTS = re.compile(r"(?:^|/)tests?(?:/|\.rs$)|_tests?\.rs$|(?:^|/)frb_generated")
BRIDGE_FUNCTION = re.compile(r"((?:^[ \t]*#\[.*\]\n)*)^[ \t]*pub (?:async )?fn (\w+)", re.M)
CALLED_BY_GENERATED_CODE = re.compile(r"\b(?:ignore|rust2dart|dart2rust)\b")
RUST_TEXT = re.compile(r'"((?:[^"\\]|\\.)*)"', re.S)
DART_TEXT = re.compile(r"'((?:[^'\\\n]|\\.)*)'")
WRAPPED = re.compile(r"\\\n\s*")
SENTENCE = 25
APP_PART_TO_COME: frozenset[str] = frozenset()


def _line(text: str, position: int) -> int:
    return text.count("\n", 0, position) + 1


def unused_bridge_functions(sources: dict[str, str], to_come: frozenset[str] = frozenset()) -> list[str]:
    app = {path: text for path, text in sources.items() if path.startswith(APP) and not path.startswith(GENERATED)}
    named = {word for text in app.values() for word in re.findall(r"\w+", text)}
    found = []
    waiting = set()
    for path, text in sorted(sources.items()):
        if not path.startswith(BRIDGE_API):
            continue
        for function in BRIDGE_FUNCTION.finditer(text):
            first, *rest = function[2].split("_")
            name = first + "".join(word.capitalize() for word in rest)
            if CALLED_BY_GENERATED_CODE.search(function[1]) or name in named:
                continue
            if function[2] in to_come:
                waiting.add(function[2])
            else:
                found.append(f"{path}:{_line(text, function.start(2))}: the app never uses {function[2]}")
    return found + [f"{name} no longer waits for its app part" for name in sorted(to_come - waiting)]


def _sentences(text: str, literal: re.Pattern[str]) -> dict[str, int]:
    found = {}
    for match in literal.finditer(text):
        words = WRAPPED.sub("", match[1]).replace("\\'", "'").replace('\\"', '"')
        if len(words) >= SENTENCE and " " in words:
            found.setdefault(words, _line(text, match.start()))
    return found


def sentences_in_both(sources: dict[str, str]) -> list[str]:
    core = {}
    for path, text in sorted(sources.items()):
        if path.endswith(".rs") and not RUST_TESTS.search(path):
            for words, line in _sentences(text, RUST_TEXT).items():
                core.setdefault(words, f"{path}:{line}")
    return [
        f"{path}:{line}: {words!r} also stands in {core[words]}"
        for path, text in sorted(sources.items())
        if path.startswith(APP) and not path.startswith(GENERATED)
        for words, line in _sentences(text, DART_TEXT).items()
        if words in core
    ]


def problems(root: Path) -> list[str]:
    listed = subprocess.run(
        ["git", "ls-files", "-z", "liquid", "meta-harness", "shared"], cwd=root, capture_output=True, text=True, check=True
    )
    paths = [
        path
        for path in listed.stdout.split("\0")
        if path.endswith((".rs", ".dart")) and "/third-party/" not in path and (root / path).exists()
    ]
    sources = {path: (root / path).read_text(encoding="utf-8") for path in paths}
    return unused_bridge_functions(sources, APP_PART_TO_COME) + sentences_in_both(sources)


if __name__ == "__main__":
    found = problems(ROOT)
    print("\n".join(found))
    sys.exit(bool(found))
