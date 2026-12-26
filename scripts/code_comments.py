import ast
import io
import re
import subprocess
import tokenize
from dataclasses import dataclass
from functools import lru_cache
from pathlib import Path, PurePosixPath

NOT_CHECKED = re.compile(
    r"^\.(?:codex|agents)/|^liquid/third-party/|(?:^|/)(?:frb_generated|GeneratedPluginRegistrant)[^/]*$"
    r"|(?:^|/)lib/src/rust/|\.g\.dart$"
)


@dataclass(frozen=True)
class Syntax:
    token: re.Pattern[str]
    nested_blocks: bool = True
    interpolation: str = ""
    interpolated_quotes: str = ""


def _syntax(literal: str, other: str = "", brackets: str = "{}", **options: object) -> Syntax:
    opening, closing = map(re.escape, brackets)
    token = rf"(?P<line>//[^\n]*)|(?P<block>/\*)|{literal}|(?P<open>{opening})|(?P<close>{closing})"
    return Syntax(re.compile(token + ("|" + other if other else "")), **options)


RUST = _syntax(
    r'(?P<prefix>(?<!\w)[bc]?r(?=#*")|(?<!\w)[bc](?="))?(?P<hashes>#*)(?P<quote>")',
    other=r"'(?:\\.[^'\n]*|[^\\'\n])'",
)
DART = _syntax(
    r"""(?P<prefix>(?<![\w$])r)?(?P<hashes>)(?P<quote>'''|\"\"\"|'|")""",
    interpolation="${", interpolated_quotes="'\"",
)
JAVASCRIPT = _syntax(
    r"""(?P<prefix>)(?P<hashes>)(?P<quote>["'`])""",
    other=(
        r"(?:(?<=[(,=:\[!&|?{};>\n])|(?<=[(,=:\[!&|?{};>]\s)|(?<=return\s))"
        r"/(?![/*])(?:\\.|\[(?:\\.|[^\]\n])*\]|[^/\\\n\[])+/[a-z]*"
    ),
    nested_blocks=False,
    interpolation="${", interpolated_quotes="`",
)
SWIFT = _syntax(
    r'(?P<prefix>)(?P<hashes>#*)(?P<quote>"""|")',
    brackets="()", interpolation="\\(", interpolated_quotes='"',
)
C_LIKE = {".c": RUST, ".rs": RUST, ".dart": DART, ".swift": SWIFT,
          **dict.fromkeys((".js", ".cjs", ".mjs", ".ts"), JAVASCRIPT)}
SHELL_TOKEN = re.compile(
    r"""'[^']*'"""
    r"""|\$'(?:[^'\\]|\\.)*'"""
    r'''|"(?:[^"\\]|\\.)*"'''
    r"""|\\."""
    r"""|<<<"""
    r"""|<<(?P<strip>-?)\s*(?P<delimiter_quote>['"]?)(?P<delimiter>[\w.-]+)(?P=delimiter_quote)"""
    r"""|(?P<comment>(?<![^\s;&|()])\#[^\n]*)"""
    r"""|(?P<newline>\n)""",
    re.DOTALL,
)


def _block_end(text: str, start: int, nested: bool) -> int:
    depth = 1
    for marker in re.compile(r"/\*|\*/" if nested else r"\*/").finditer(text, start + 2):
        depth += 1 if marker[0] == "/*" else -1
        if depth == 0:
            return marker.end()
    return len(text)


@lru_cache
def _boundary(opening, escape, closing):
    return re.compile("|".join(re.escape(part) for part in (opening, escape, closing) if part))


def _string_end(text, syntax, literal, found):
    quote, hashes = literal["quote"], literal["hashes"]
    closing = quote + hashes
    if (literal["prefix"] or "").endswith("r"):
        end = text.find(closing, literal.end())
        return len(text) if end < 0 else end + len(closing)
    escape = "\\" + hashes
    opening = syntax.interpolation if quote[0] in syntax.interpolated_quotes else ""
    boundary = _boundary(opening.replace("\\", escape), escape, closing)
    position = literal.end()
    while match := boundary.search(text, position):
        if match[0] == closing:
            return match.end()
        if match[0] == escape:
            position = match.end() + 1
        else:
            position = _scan_code(text, syntax, match.end(), found, True)
    return len(text)


def _scan_code(text, syntax, position, found, interpolated):
    depth = 0
    while match := syntax.token.search(text, position):
        position = match.end()
        if match["line"]:
            found.append((match.start(), match[0]))
        elif match["block"]:
            position = _block_end(text, match.start(), syntax.nested_blocks)
            found.append((match.start(), text[match.start() : position]))
        elif match["quote"]:
            position = _string_end(text, syntax, match, found)
        elif match["open"]:
            depth += 1
        elif match["close"]:
            if interpolated and depth == 0:
                return position
            depth -= 1
    return len(text)


def _shell_comments(text: str) -> list[tuple[int, str]]:
    found = []
    heredocs: list[re.Pattern[str]] = []
    position = 0
    while match := SHELL_TOKEN.search(text, position):
        position = match.end()
        if match["comment"]:
            found.append((match.start(), match[0]))
        elif match["delimiter"]:
            indent = r"[ \t]*" if match["strip"] else ""
            heredocs.append(re.compile(rf"^{indent}{re.escape(match['delimiter'])}$", re.MULTILINE))
        elif match["newline"]:
            for heredoc in heredocs:
                if closing := heredoc.search(text, position):
                    position = closing.end()
            heredocs.clear()
    return found


def _powershell_comments(text: str) -> list[tuple[int, str]]:
    token = re.compile(
        r"""'(?:[^']|'')*'|"(?:`.|[^"`])*"|<#.*?#>|(?<![^\s;|&(){}])\#[^\n]*""", re.DOTALL
    )
    return [(match.start(), match[0]) for match in token.finditer(text) if match[0][0] in "<#"]


def _python_comments(text: str) -> list[tuple[int, str]]:
    tokens = tokenize.generate_tokens(io.StringIO(text).readline)
    found = [(t.start[0], t.string) for t in tokens if t.type == tokenize.COMMENT
             and not (t.start == (1, 0) and t.string.startswith("#!"))]
    scopes = (ast.Module, ast.ClassDef, ast.FunctionDef, ast.AsyncFunctionDef)
    for node in ast.walk(ast.parse(text)):
        if isinstance(node, scopes) and ast.get_docstring(node, clean=False) is not None:
            first = node.body[0]
            found.append((first.lineno, ast.get_source_segment(text, first) or ""))
    return sorted(found)


def find_comments(path: str, text: str) -> list[tuple[int, str]]:
    suffix = PurePosixPath(path).suffix
    found: list[tuple[int, str]] = []
    if suffix == ".py":
        return _python_comments(text)
    elif suffix == ".sh":
        found = _shell_comments(text)
    elif suffix == ".ps1":
        found = _powershell_comments(text)
    elif suffix in C_LIKE:
        _scan_code(text, C_LIKE[suffix], 0, found, False)
    return [(text.count("\n", 0, offset) + 1, comment) for offset, comment in found
            if offset or not comment.startswith("#!")]


def is_checked(path: str) -> bool:
    suffix = PurePosixPath(path).suffix
    return suffix in {*C_LIKE, ".py", ".sh", ".ps1"} and not NOT_CHECKED.search(path)


def repository_comments(root: Path) -> list[str]:
    listed = subprocess.check_output(["git", "ls-files", "-z"], cwd=root, text=True)
    problems = []
    for path in filter(is_checked, listed.split("\0")):
        source = root / path
        if source.is_file():
            text = source.read_text(encoding="utf-8")
            for line, comment in find_comments(path, text):
                problems.append(f"{path}:{line}: {comment.splitlines()[0]}")
    return problems
