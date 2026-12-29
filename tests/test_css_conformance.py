import hashlib
import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
RUNTIME = ROOT / "liquid/liquid-app-runtime/src"
FOLDER = ROOT / "liquid/app/test/css_conformance"
RUST = "\n".join(path.read_text() for path in sorted((RUNTIME / "css").rglob("*.rs")))


def find(pattern, text):
    found = re.search(pattern, text, re.S)
    if not found:
        raise AssertionError(f"the App runtime no longer matches {pattern}; update this test")
    return found[1]


def rows():
    kinds = {}
    for line in (RUNTIME / "css/property/properties.txt").read_text().splitlines():
        name, _, kind, *cells = line.split(" | ")
        if kind not in ("ignored", "only", "unbuilt", "alias") and name != "font-size-kind":
            kinds.setdefault(kind.rstrip("%-"), {})[name] = cells[0].split() if cells and cells[0] not in ("-", "!") else []
    return kinds


def arms(function):
    body = find(rf"\bfn {function}\b(.*?)\n\}}", RUST)
    return {word for arm in re.findall(r'((?:"[\w-]+"\s*\|?\s*)+)=>', body) for word in re.findall(r'"([\w-]+)"', arm)}


def families(name):
    sideless = re.sub(r"-(top|right|bottom|left)\b", "", name)
    return {name, sideless, *(name[:at.start()] for at in re.finditer("-", name))}


def plain(css):
    return re.sub(r"""/\*.*?\*/|("|')(?:\\.|(?!\1).)*\1""", lambda found: '""' if found[1] else " ", css, flags=re.S)


def queries(css):
    return " ".join(re.findall(r"@media([^{]*)\{", css))


def recorded(text, blocks):
    marks = []
    for block in re.split(r"^=== ", text, flags=re.M)[1:]:
        name, mark = block.partition("\n")[0].split()
        options = dict(word.partition("=")[::2] for word in blocks.get(name, name).partition("\n")[0].split()[1:])
        shots = re.split(r"^# .*\n", block.partition("\n")[2], flags=re.M)
        views = 2 * (1 + ("dark" in options)) * len(options.get("widths", "").split(",")) * len(options.get("at", "").split(","))
        whole = not shots[0] and len(shots) == views + 1
        drawn = all(re.match(r"[a-z][\w.-]* (?:-|[-\d])", shot) and ("paint" not in options or re.search(r"^:$", shot, re.M)) for shot in shots[1:])
        marks.append((name, mark if whole and drawn else "incomplete"))
    return marks


class Cases:
    def __init__(self):
        self.marks, self.blocks, self.css, self.views = {}, {}, "", ""
        shared = (FOLDER / "base.css").read_text()
        for path in sorted((FOLDER / "cases").glob("*.txt")):
            blocks = re.split(r"^=== ", path.read_text(), flags=re.M)[1:]
            self.marks[path.name] = [(block.split()[0], hashlib.sha256((shared + block.rstrip()).encode()).hexdigest()[:8]) for block in blocks]
            self.blocks[path.name] = {block.split()[0]: block for block in blocks}
            for block in blocks:
                css, view = block.partition("\n")[2].split("\n---\n")[:2]
                self.css += css + "\n"
                self.views += view + "\n"
        self.css = plain(self.css)
        self.values = {}
        for name, value in re.findall(r"(?<![\w-])([a-z-]+)\s*:\s*([^;{}]+)[;}]", self.css):
            self.values.setdefault(name, set()).update(re.findall(r"[\w-]+", value.lower()))


CASES = Cases()


class CssConformance(unittest.TestCase):
    def missing(self, wanted, used):
        self.assertGreater(len(wanted), 1)
        self.assertEqual(sorted(word for word in wanted if not used(word)), [], "write a case in " + str(FOLDER / "cases"))

    def test_every_property_has_a_case(self):
        self.missing({name for kind in rows().values() for name in kind}, lambda name: {name, "-webkit-" + name} & set(CASES.values))

    def test_every_keyword_has_a_case(self):
        words = {(name, word) for kind in ["word", "length"] for name, words in rows()[kind].items() for word in words}
        self.missing(words, lambda pair: any(pair[1] in CASES.values.get(name, ()) for name in families(pair[0])))

    def test_every_value_form_has_a_case(self):
        number = r"(?<![\w#.-])[-+]?[\d.]+"
        self.missing(arms("dimension"), lambda unit: re.search(rf"{number}{unit}\b", CASES.css))
        listed = " ".join(find(rf'\bconst {name}: &str = "([^"]*)"', RUST) for name in ["FILTERS", "SHAPES", "HINT", "FUNCTIONS"])
        functions = set(re.findall(r"([\w-]+)\(", listed)) - {"var"}
        self.missing(functions | {"var", "calc", "min", "max", "clamp"}, lambda name: re.search(rf"(?<![\w-]){name}\(", CASES.css))

    def test_every_selector_and_at_rule_has_a_case(self):
        states = re.findall(r":[\w-]+\(?", find(r'\bconst STATES: &str = "(:[^"]*)"', RUST))
        media = re.findall(r"\(([\w-]+)", find(r'\bconst MEDIA: &str = "([^"]*)"', RUST))
        self.missing(set(states), lambda state: re.search(re.escape(state) + r"(?![\w-])" if state[-1] != "(" else re.escape(state), CASES.css))
        self.missing({"@media", "@keyframes", "@font-face", "::before", "::after", "::placeholder"}, CASES.css.__contains__)
        self.missing(set(media), lambda name: re.search(rf"\({name}\b", queries(CASES.css)))

    def test_every_element_has_a_case(self):
        script = (RUNTIME / "sdk/markup.js").read_text()
        names = " ".join(find(rf'\b{group} = words\("([^"]*)"\)', script) for group in ["TAGS", "SHAPES"])
        self.missing(set(names.split()), lambda tag: re.search(rf"<{tag}[\s/>]", CASES.views))

    def test_every_case_has_its_current_reference(self):
        written = {path.name: recorded(path.read_text(), CASES.blocks.get(path.name, {})) for path in (FOLDER / "expected").glob("*.txt")}
        self.assertEqual(written, CASES.marks, "run node scripts/css-reference.mjs")
        for topic, marks in written.items():
            self.assertEqual(len(marks), len(dict(marks)), topic)

    def test_a_reference_without_its_views_is_not_current(self):
        blocks = {"a": "a widths=1,2 paint=5\n"}
        whole = "=== a 1234\n" + "# 1\ndiv 0 0 1 1\n:\n" * 4
        self.assertEqual(recorded(whole, blocks), [("a", "1234")])
        for part in ["=== a 1234\n", "=== a 1234\n# 1\n:\n", whole.replace(":\n", "", 1), whole[:-20], "=== a 1234\n" + "# 1\n" * 4]:
            self.assertEqual(recorded(part, blocks), [("a", "incomplete")], part)

    def test_only_css_that_applies_counts_as_covered(self):
        css = plain('a { /* float: left; */ content: "gap: 1px;"; width: 1px; } @media (min-width: 9px) { }')
        self.assertNotRegex(css, "float|gap")
        self.assertEqual(queries(css).split(), ["(min-width:", "9px)"])


if __name__ == "__main__":
    unittest.main()
