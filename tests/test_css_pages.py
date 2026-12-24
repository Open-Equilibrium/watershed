import json
import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
PLAIN = 'export default () => <p>a</p>;'


def node(program, given=None, root=ROOT, **env):
    result = subprocess.run(["node", "--input-type=module", "-e", program], cwd=root, text=True, capture_output=True,
                            input=json.dumps(given), env={**os.environ, **env}, timeout=90)
    if result.returncode:
        raise AssertionError(result.stderr)
    return json.loads(result.stdout)


READ = 'import { readFileSync } from "node:fs"; const given = JSON.parse(readFileSync(0, "utf8")); const say = value => console.log(JSON.stringify(value));'


class CssPages(unittest.TestCase):
    def setUp(self):
        self.folder = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, self.folder)
        self.out = self.folder / "out"
        self.lab = self.folder / "lab"
        self.lab.mkdir()

    def app(self, path, ui=PLAIN, spec="{}"):
        app = self.folder / path
        app.mkdir(parents=True)
        (app / "app.ts").write_text('import { app } from "liquid:app"; export default app(' + spec + ");")
        (app / "ui.tsx").write_text(ui)
        return app

    def program(self, path, text):
        file = self.lab / path
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_text(text)
        file.chmod(0o755)

    def pages(self, *args, out=None):
        return subprocess.run(["node", "scripts/css-pages.mjs", *map(str, args), "--out", str(out or self.out)], cwd=ROOT,
                              capture_output=True, text=True, env={**os.environ, "APP_LAB_FOLDER": str(self.lab)}, timeout=90)

    def refused(self, *args, says, out=None):
        result = self.pages(*args, out=out)
        self.assertEqual(result.returncode, 2, result.stderr)
        self.assertIn(says, result.stderr)

    def test_unusable_requests_are_refused_before_anything_is_written(self):
        self.app("a/p001")
        for side in ["0", "-1", "1.5", "many"]:
            self.refused(self.folder / "a", f"--side={side}", says="--side")
        self.refused(self.folder / "a", "--only=p001,p002", says="p002")
        self.assertFalse(self.out.exists())

    def test_apps_never_share_their_output(self):
        for path in ["a/p001", "b/P001", "c/p001-peeled"]:
            self.app(path)
        self.refused(self.folder / "a", self.folder / "b", says="share")
        self.refused(self.folder / "a", self.folder / "c", says="share")

    def test_the_output_never_replaces_an_app(self):
        app = self.app("out/work/p001")
        (self.folder / "link").symlink_to(self.out)
        for out in [self.out, self.folder / "link", app]:
            self.refused(app.parent, says="overwrite", out=out)
        self.assertEqual((app / "ui.tsx").read_text(), PLAIN)

    def test_recording_reports_the_apps_that_did_not_draw(self):
        self.app("a/p001")
        self.app("a/p002", 'export default () => { throw new Error("no view"); };')
        for _ in range(2):
            result = self.pages(self.folder / "a", "--record")
            self.assertEqual(result.returncode, 1)
            self.assertIn("1 of 2 pages recorded", result.stdout)
            self.assertIn("p002: no view", result.stderr)

    def test_a_broken_check_is_no_refusal(self):
        self.app("a/p001")
        self.program("app_lab", "#!/bin/sh\nexit 3\n")
        for _ in range(2):
            result = self.pages(self.folder / "a")
            self.assertEqual(result.returncode, 1)
            self.assertIn("p001: the check broke: 3", result.stderr)
            self.assertIn("refused: 0, failed: 1", result.stdout)
            self.assertIn("1 pages in", result.stdout)

    def test_only_a_verdict_on_the_app_refuses_it(self):
        check = READ + 'import { checked } from "./scripts/css-pages/liquid.mjs"; say(await checked("x").catch(error => ({ broke: error.message })));'
        for script, answer in [
            ("exit 0", None),
            ("echo 'error: ui.tsx:1:1: <x> is not supported'; exit 1", "ui.tsx:1:1: <x> is not supported"),
            ("echo 'error: the App worker is unavailable: gone' >&2; exit 1", {"broke": "the check broke: the App worker is unavailable: gone"}),
            ("echo 'error: half'; kill -9 $$", {"broke": "the check broke: half"}),
        ]:
            self.program("app_lab", f"#!/bin/sh\n{script}\n")
            self.assertEqual(node(check, APP_LAB_FOLDER=str(self.lab)), answer)

    def test_a_liquid_that_does_not_start_fails_its_job_only(self):
        judge = READ + '''import { Liquid } from "./scripts/css-pages/liquid.mjs";
            const liquid = new Liquid(); say([await liquid.judge({}), await liquid.judge({ more: "x".repeat(1 << 20) })]); liquid.stop();'''
        for answer in node(judge, APP_LAB_FOLDER=str(self.lab)):
            self.assertIn("Liquid ended: ", answer["failed"])

    def test_a_new_palette_records_the_pages_anew(self):
        root, tokens = self.folder / "copy", "liquid/app/lib/src/theme/tokens.g.dart"
        shutil.copytree(ROOT / "scripts", root / "scripts")
        (root / tokens).parent.mkdir(parents=True)
        (root / "node_modules").symlink_to((ROOT / "node_modules").resolve())
        keys = READ + 'import { keysOf } from "./scripts/css-pages/inputs.mjs"; say(keysOf(given).chromium);'
        text = (ROOT / tokens).read_text()
        seen = []
        for palette in [text, text, text.replace("accent: Color(0xFF", "accent: Color(0xFF123456), old: Color(0xFF")]:
            (root / tokens).write_text(palette)
            seen.append(node(keys, str(self.lab), root))
        self.assertEqual(seen[0], seen[1])
        self.assertNotEqual(seen[0], seen[2])

    def test_a_1x_match_excuses_only_its_own_deviation(self):
        shot = self.folder / "390-light"
        look = {"depth": 0, "tag": "p", "type": "", "display": "block", "font": "Ahem", "letterSpacing": "normal", "text": 1}
        shot.with_suffix(".json").write_text(json.dumps([look]))
        shot.with_suffix(".txt").write_text("# 390\np 0 0 100 20 | 0 0 50 20\n")
        (self.folder / "flat").mkdir()
        flat = self.folder / "flat/390-light.txt"
        boxes = [{"at": 0, "want": [0, 0, 100, 20], "got": [0, 0, 100, 21]}, {"at": 0, "lines": [[0, 0, 50, 20]], "drew": [[0, 0, 70, 20]]}]
        causes = READ + '''import { causesOf, flatOf } from "./scripts/css-pages/causes.mjs"; const flat = flatOf(given.boxes, given.flat);
            say([flat, causesOf({ boxes: given.boxes, spots: [], flat }, given.shot).map(({ name }) => name)]);'''
        given = {"boxes": boxes, "flat": str(flat), "shot": str(shot)}
        self.assertEqual(node(causes, given)[0], [])
        flat.write_text("# 390\np 0 0 100 21 | 0 0 60 20\n")
        self.assertEqual(node(causes, given), [[0], ["laid out as on a 1x screen", "text width: Ahem"]])
        self.assertEqual(node(causes.replace("spots: []", 'spots: [], said: ["cut\\nshort"]'), given)[1][-1], "said while drawing: cut")

    def test_peeling_takes_only_what_is_refused(self):
        peel = READ + '''import { writeFileSync } from "node:fs"; import { peeled } from "./scripts/css-pages/peel.mjs"; const made = [];
            for (const [file, text, message] of given.cases) {
              const path = `${given.folder}/${file}`; writeFileSync(path, text); let turn = 0;
              await peeled(given.folder, async () => turn++ ? null : `${file}:1:1: ${message}`); made.push(readFileSync(path, "utf8"));
            } say(made);'''
        cases = [
            ("a.css", "/* zoom: 1; */ a { content: 'zoom: 2;'; zoom: 3; top: 0; } b{zoom:4}", "the property zoom is not supported",
             "/* zoom: 1; */ a { content: 'zoom: 2;';  top: 0; } b{}"),
            ("a.tsx", "<a style={{ backdropFilter: x, filter: y, top: 0 }} />", "<a> the property filter is not supported", "<a style={{ backdropFilter: x,  top: 0 }} />"),
            ("a.tsx", "<a style={{ rowGap: 1, 'gap': 2 }} />", "<a> the property gap is not supported", "<a style={{ rowGap: 1, }} />"),
            ("a.tsx", '<a title="no ping = 1" ping = {b > 1} id="c" />', "<a> has no prop ping", '<a title="no ping = 1" id="c" />'),
        ]
        self.assertEqual(node(peel, {"folder": str(self.folder), "cases": [case[:3] for case in cases]}), [case[3] for case in cases])

    def test_chromium_draws_every_root_and_row_and_keeps_the_size_of_a_canvas(self):
        app = self.app("a/p001", '''import { useEffect, useQuery, useState } from "liquid:app";
            export default () => { const [turn, next] = useState(0); useEffect(() => { if (turn < 3) next(turn + 1); });
              return <><p>{useQuery("names").map(name => <b>{name}</b>)}</p>{turn > 1 && <i>new</i>}<div>b</div><canvas width={40} height={20} draw={() => {}} /></>; };''', '''{
            queries: { names: database => database.table("rows").list().map(({ fields }) => fields.name) },
            actions: { seed(database) { const rows = database.table("rows"), first = rows.insert({ name: "a" }); rows.insert({ name: "b" }); rows.remove(first); rows.insert({ name: "c" }); } },
        }''')
        lines = node(READ + '''import { browserOf, record, stageOf } from "./scripts/css-pages/chromium.mjs";
            const held = await browserOf("reference"), { faults } = await record(await stageOf(held), given.app, given.out, { shots: ["390-light"] });
            await held.browser.close(); const [text, looks] = ["txt", "json"].map(end => readFileSync(`${given.out}/390-light.${end}`, "utf8"));
            say({ faults: faults ?? null, lines: text.trim().split("\\n").slice(1), tags: JSON.parse(looks).map(({ tag }) => tag) });''',
                     {"app": str(app), "out": str(self.out)})
        self.assertIsNone(lines["faults"])
        self.assertEqual(lines["tags"], ["p", "b", "b", "i", "div", "canvas"])
        self.assertEqual([line.split()[0] for line in lines["lines"]], lines["tags"])
        self.assertEqual(lines["lines"][-1].split()[3:5], ["40", "20"])

    def test_a_paused_animation_stays_where_it_is(self):
        moves = "@keyframes go { to { translate: 100px; } } p, b { display: block; width: 10px; animation: go 4s linear -0.5s infinite; } p { animation-play-state: paused; }"
        app = self.app("a/p001", '''import "./a.css"; export default () => <div><p>a</p><b>b</b></div>;''')
        (app / "a.css").write_text(moves)
        lines = node(READ + '''import { browserOf, record, stageOf } from "./scripts/css-pages/chromium.mjs";
            const held = await browserOf("reference"); await record(await stageOf(held), given.app, given.out, { shots: ["390-light"] });
            await held.browser.close(); say(readFileSync(`${given.out}/390-light.txt`, "utf8").trim().split("\\n").slice(1));''',
                     {"app": str(app), "out": str(self.out)})
        left = {line.split()[0]: float(line.split()[1]) for line in lines}
        self.assertEqual(left["p"], 12.5)
        self.assertEqual(left["b"], 62.5)


class CssReference(unittest.TestCase):
    def test_unknown_cases_and_options_are_refused(self):
        for args, says in [(["--check", "at-rules", "no-such"], "no-such"), (["--chek", "at-rules"], "--chek")]:
            result = subprocess.run(["node", "scripts/css-reference.mjs", *args], cwd=ROOT, capture_output=True, text=True, timeout=90)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn(says, result.stderr)

    def test_paint_needs_a_distance(self):
        read = READ + '''import { casesOf } from "./scripts/css-cases.mjs"; say(given.map(paint => {
            try { return casesOf("a.txt", `=== b ${paint}\\n---\\n<p />`, "").length; } catch (error) { return error.message.slice(0, 7); } }));'''
        self.assertEqual(node(read, ["", "paint", "paint=5", "paint=0", "paint=-1", "paint=x"]), [1, 1, 1, "a.txt b", "a.txt b", "a.txt b"])

    def test_every_picture_has_a_name_of_its_own(self):
        names = node(READ + '''import { pictureOf } from "./scripts/css-cases.mjs"; const all = [];
            for (const width of [200, 400]) for (const dark of [false, true]) for (const time of [null, 0, 500]) for (const scale of [1, 2]) for (const engine of ["gpu", "software"])
              all.push(pictureOf({ file: "a.txt", name: "b" }, { width, dark, time, scale, engine })); say(all);''')
        self.assertEqual(len(set(names)), 48)


if __name__ == "__main__":
    unittest.main()
