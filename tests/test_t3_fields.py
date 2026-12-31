import json
import re
import unittest
from pathlib import Path

HARNESS = Path(__file__).resolve().parents[1] / "meta-harness"
CORE = HARNESS / "meta-harness-core/src"
KINDS = {
    "string": "String ShownName ShownText ShownLines PathBuf",
    "number": "u32 u64 f64",
    "boolean": "bool",
}
STRUCT = re.compile(r'^    pub struct (\w+)(?: of "([^"]+)")? \{\n(.*?)^    \}', re.M | re.S)
FIELD = re.compile(r'(\w+): (.*?)(?: = "([^"]+)"(?: required| nonblank)?)?(?:\s*=> (.*))?,', re.S)
ROW = re.compile(
    r'-> ([^=;]+?)\s*= \w+\((?:\w+, )*"([\w.]+)",[^;]*?\)(?:\s+at ([^;]+))?;', re.S
)
SENT = re.compile(
    r'"([\w./-]+)",\s*(?:json!\()?(?=\{)|json!\((?=\{\s*"type":\s*"([\w-]+\.[\w.-]+)")'
)
PLAIN = re.compile(r'\["\w+"\](?!\s*=[^=])|\.get\("\w+"\)')
TOKEN = re.compile(r'"([^"]*)"(\s*:)?|[{}()\[\]]')


def sent_places(text: str) -> list[str]:
    places, inside, key = [], [], ""
    for token in TOKEN.finditer(text):
        if token[2]:
            key = token[1]
            places.append(".".join([*filter(None, inside), key]))
        elif token[0] in "{[(":
            inside.append({"{": key, "[": f"{key}.[]", "(": ""}[token[0]])
            key = key if token[0] == "(" else ""
        elif token[0] in "}])":
            inside.pop()
            if not inside:
                break
    return places


class Check:
    def __init__(self, described: dict, source: str) -> None:
        self.t3, self.shared, self.source = described["requests"], described["shared"], source
        blocks = re.findall(r"^answers! \{\n(.*?)^\}", source, re.M | re.S)
        self.types = {name: rest for name, *rest in STRUCT.findall("\n".join(blocks))}
        self.gone, self.read, self.open = [], set(), set()
        self.places, self.unread, self.sent = set(), set(), 0
        self.words = {form for fields in self.shared for form in fields.values() if isinstance(form, str)}
        self.answers()
        self.requests()

    def forms(self, shape) -> list:
        if isinstance(shape, list):
            return [form for part in shape for form in self.forms(part)]
        return [self.shared[shape]] if isinstance(shape, int) else [shape]

    def at(self, shape, place: str):
        for key in filter(None, place.split(".")):
            forms = self.forms(shape)
            told = [form for form in forms if isinstance(form, dict)]
            shape = [form[key] for form in told if key in form] if told or "?" not in forms else "?"
        return shape

    def answer(self, place: str):
        tag = max((tag for tag in self.t3 if f"{place}.".startswith(f"{tag}.")), key=len, default="")
        return self.at(self.t3[tag]["answer"], place[len(tag):]) if tag else []

    def answers(self) -> None:
        for name, (place, _) in self.types.items():
            if place:
                self.value(name, self.answer(place), place)
        for kinds, tag, parts in ROW.findall(self.source):
            places = [f"{tag}.{part}" for part in re.findall(r'"([^"]+)"', parts)] or [tag]
            for kind, place in zip(re.split(r", (?![^<]*>)", kinds.strip("()")), places):
                if kind:
                    self.value(kind, self.answer(place), place)

    def value(self, kind: str, shape, place: str) -> None:
        forms = self.forms(shape)
        outer = re.fullmatch(r"(Option|Vec|BTreeMap)<(?:String, )?(.*)>", kind, re.S)
        wanted = next((name for name, kinds in KINDS.items() if kind in kinds.split()), None)
        if not forms:
            self.gone.append(f"T3 no longer sends {place}")
        elif forms == ["?"]:
            self.open.add((kind, place))
        elif outer:
            step = {"Option": "", "Vec": ".[]", "BTreeMap": ".{}"}[outer[1]]
            self.value(outer[2], self.at(shape, step), place + step)
        elif kind in self.types:
            self.fields(kind, shape, place)
        elif wanted and not any(form in ("?", wanted) for form in map(self.kind, forms)):
            self.gone.append(f"T3 no longer sends {place} as a {wanted}")

    def kind(self, form) -> str:
        return "string" if str(form).startswith("=") else form if isinstance(form, str) else ""

    def fields(self, name: str, shape, where: str) -> None:
        if (name, where) in self.read:
            return
        self.read.add((name, where))
        for part in re.split(r"^        pub ", self.types[name][1], flags=re.M)[1:]:
            text = re.sub(r"\n\s*#\[.*", "", part).strip()
            field, kind, place, reader = FIELD.fullmatch(text).groups()
            if reader and reader.endswith("::of") and not place and kind in self.types:
                self.value(kind, shape, where)
            elif reader and not place:
                self.unread.update({f"{name}.{field}"} if reader != "later" else ())
            else:
                self.places.add(f"{name}.{field}")
                known = not reader or any(word in self.types for word in re.findall(r"\w+", kind))
                place = place or field
                self.value(kind if known else "", self.at(shape, place), f"{where}.{place}")

    def requests(self) -> None:
        commands = self.forms(self.t3["orchestration.dispatchCommand"]["sent"])
        for call in SENT.finditer(self.source):
            tag = call[1] or call[2]
            payload = [form for form in commands if f"={tag}" in self.forms(form.get("type"))]
            payload = payload or self.t3.get(tag, {}).get("sent")
            if payload is None and re.search(r"[./]", tag) and f"={tag}" not in self.words:
                self.gone.append(f"T3 no longer takes {tag}")
            for place in sent_places(self.source[call.end():]) if payload is not None else []:
                self.sent += 1
                if not self.at(payload, place):
                    self.gone.append(f"T3 no longer takes {place} in {tag}")


def product_source() -> str:
    files = (path for path in sorted(CORE.rglob("*.rs")) if path != CORE / "t3/answer.rs")
    return "\n".join(
        path.read_text() for path in files
        if not {"tests", "harness", "harness.rs"} & set(path.relative_to(CORE).parts)
    )


class T3FieldsTests(unittest.TestCase):
    def test_the_pinned_t3_still_has_every_place_meta_harness_names(self) -> None:
        t3 = json.loads((HARNESS / "t3-fields.json").read_text())
        lock = dict(line.split() for line in (HARNESS / "t3.lock").read_text().splitlines()
                    if not line.startswith("#"))
        self.assertEqual((t3["version"], t3["source"]), (lock["version"], lock["source"]),
                         "run node scripts/export-t3-fields.mjs")
        source = product_source()
        check = Check(t3, source)
        print(
            f"\nT3 {t3['version']}: {len(check.places)} declared answer fields and {check.sent} "
            f"literal request fields found. The check covers paths and some primitive types. "
            f"It cannot verify values, dynamic payloads, custom conversions or plain reads "
            f"({len(PLAIN.findall(source))} indexing patterns). "
            f"Fields read only by custom code ({len(check.unread)}): {', '.join(sorted(check.unread))}. "
            f"Unknown T3 schemas ({len(check.open)}): {', '.join(sorted(p for _, p in check.open))}."
        )
        self.assertEqual(sorted(set(check.gone)), [])
        placed = {name for name, _ in check.read}
        placed |= {word for kind, _ in check.open for word in re.findall(r"\w+", kind)}
        self.assertEqual(sorted(set(check.types) - placed), [], 'add of "<where T3 sends it>"')

    def test_a_renamed_or_changed_field_is_named(self) -> None:
        source = """
answers! {
    pub struct Track of "tracks.list.[]" {
        pub key: String = "id" required,
        pub plays: u32 = "stats.plays",
        pub singers: Vec<Singer> => singers_of,
    }

    pub struct Singer {
        pub name: ShownName,
    }
}
        [Nothing] Lead => lead -> Option<Singer> = ask("tracks.lead", {"track": id}) at "lead";
        self.call("tracks.add", json!({"track": {"id": id}, "list": [{"at": now()}]}));
        self.dispatch(json!({"type": "track.play", "loud": true}));
"""
        old = {
            "requests": {
                "tracks.list": {"sent": 0, "answer": {"[]": 1}},
                "tracks.lead": {"sent": 5, "answer": 3},
                "tracks.add": {"sent": 5, "answer": "?"},
                "orchestration.dispatchCommand": {"sent": [6], "answer": "?"},
            },
            "shared": [
                {}, {"id": "string", "stats": 2}, {"plays": "number"}, {"lead": [4, "?"]},
                {"name": "string"}, {"track": ["string", 1], "list": {"[]": 7}},
                {"type": "=track.play", "loud": "boolean"}, {"at": "number"},
            ],
        }
        self.assertEqual(Check(old, source).gone, [])
        for shape, was, now, said in [
            (1, "id", "key", ["sends tracks.list.[].id", "takes track.id in tracks.add"]),
            (2, "plays", "played", ["sends tracks.list.[].stats.plays"]),
            (4, "name", "title", ["sends tracks.lead.lead.name"]),
            (5, "track", "song", ["takes track in tracks.lead", "takes track in tracks.add",
                                  "takes track.id in tracks.add"]),
            (6, "loud", "volume", ["takes loud in track.play"]),
            (7, "at", "since", ["takes list.[].at in tracks.add"]),
        ]:
            with self.subTest(was):
                new = json.loads(json.dumps(old))
                new["shared"][shape][now] = new["shared"][shape].pop(was)
                self.assertEqual(Check(new, source).gone, [f"T3 no longer {line}" for line in said])
        old["shared"][2]["plays"] = "string"
        changed = "T3 no longer sends tracks.list.[].stats.plays as a number"
        self.assertEqual(Check(old, source).gone, [changed])


if __name__ == "__main__":
    unittest.main()
