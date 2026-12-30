import base64
import hashlib
import io
import json
import os
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import time
import unittest
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
APP = ROOT / "liquid/app/build/macos/Build/Products/Debug/Liquid.app"
BUNDLED = APP / "Contents/Frameworks/App.framework/Resources/flutter_assets/assets/office"
ENGINE = ROOT / "liquid/app/assets/office/engine"
WORD = "http://schemas.openxmlformats.org/wordprocessingml/2006/main"
SHEET = "http://schemas.openxmlformats.org/spreadsheetml/2006/main"
RELATIONS = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
PIXEL = base64.b64decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==")
PACKAGE = "http://schemas.openxmlformats.org/package/2006"
OFFICE = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument"
WORD_READS = {
    "beginRegionLayout", "buildDisplayListFrame", "buildDisplayPagesFrame", "clearFonts", "hasStory",
    "layoutDocumentWithRegionsPrefixRetainedJson", "layoutFontRequirementsJson", "mediaSource", "openDocx",
    "outlineGlyphJson", "registerFont", "registerSubstituteFont", "releaseDisplayPagesFrame", "resumeRegionLayout",
    "setDisplayWindow", "storySegments"}
WASM_IMPORTS = """
const { gunzipSync } = await import('node:zlib');
const { readFileSync } = await import('node:fs');
const found = new Set();
for (const path of process.argv.slice(1)) {
  const plain = gunzipSync(readFileSync(path));
  let at = plain.indexOf(10) + 1;
  for (const [name, length] of JSON.parse(plain.subarray(0, at)).files) {
    const content = plain.subarray(at, (at += length));
    if (!name.endsWith('.wasm')) continue;
    for (const { name } of WebAssembly.Module.imports(new WebAssembly.Module(content))) found.add(name);
  }
}
console.log(JSON.stringify([...found]));
"""
SERIF_FACES = """
import { registerHooks } from 'node:module';
const stub = `const face = (family) => ({ family, weight: 400, style: 'normal' });
  export const configureFontCdn = () => {}, resolveBundledFamilyFace = () => null, resolveLastResortFace = () => face('Carlito');
  export const resolveMetricCompatFace = (family) => face(family === 'SimSun' ? 'Noto Serif SC' : 'Noto Sans TC');
  export const resolveScriptFallbackFace = () => face('Noto Sans SC'), loadBundledFontBytes = async ({ family }) => family;`;
registerHooks({
  resolve: (name, context, next) =>
    name.startsWith('@') ? { url: 'data:text/javascript,' + encodeURIComponent(stub), shortCircuit: true } : next(name, context),
  load: (url, context, next) => next(url, url.startsWith('file:') ? { ...context, format: 'module' } : context),
});
const [viewer, system] = process.argv.slice(1);
globalThis.self = globalThis;
self.fonts = new Set();
globalThis.FontFace = class {
  constructor(name, source, { unicodeRange = 'all' }) { Object.assign(this, { name, source, unicodeRange }); }
  async load() { if (this.source.startsWith('local') && system === 'without') throw new Error('no such font'); return this; }
};
const { sheetFonts } = await import(viewer + '/sheet_fonts.js');
await sheetFonts()([{ commands: ['SimSun', 'PMingLiU'].map((fontFamily) => ({ op: 'text', fontFamily })) }]);
const covers = (range) => range === 'all' ? 'all' : ['A', '\u4e2d', '\uff0c'].map((one) => range.split(', ').some((part) => {
  const [from, to] = part.slice(2).split('-').map((end) => parseInt(end, 16));
  return one.codePointAt(0) >= from && one.codePointAt(0) <= to;
}));
console.log(JSON.stringify([...self.fonts].map(({ name, source, unicodeRange }) => [name, source, covers(unicodeRange)])));
"""
CLOCK = {"now", "getTimezoneOffset"}
CHANCE = {"getRandomValues", "random"}
VALUES = {
    "Error", "call", "error", "get", "get_unchecked", "instanceof_Object", "instanceof_Uint8Array", "keys", "length",
    "new", "new_from_slice", "new_with_length", "prototypesetcall", "push", "set", "set_name", "static_accessor_GLOBAL",
    "static_accessor_GLOBAL_THIS", "static_accessor_SELF", "static_accessor_WINDOW", "warn"}
ANSWERS = {
    "forged": "globalThis.fetch = async () => new Response('forged')",
    "gone": "globalThis.fetch = async () => new Response('gone', { status: 404 })",
    "offline": "globalThis.fetch = async () => { throw new TypeError('offline') }"}
REASONS = {"forged": "failed SHA-512 verification", "gone": "404", "offline": "download https://packages.invalid/"}


SCOPED = ("docx", "xlsx", "pptx", "fonts", "fonts-latin", "fonts-cjk")
PACKAGES = {**{name: f"@betteroffice/{name}" for name in SCOPED}, "pele": "pele"}
PACKED = {
    "docx": ("dist/generated/edit/docx_edit_bg.wasm",), "xlsx": ("dist/generated/xlsx_wasm_lean_bg.wasm",),
    "pptx": ("dist/generated/pptx_wasm_lean_bg.wasm", "dist/generated/metafile_svg_wasm_bg.wasm"),
    "fonts": ("dist/decoder/fontpack.wasm",), "pele": ("dist/pele.global.js",)}


def package(name):
    places = (".", "./editor", "./layout", "./layout/render", "./yrs", "./headless")
    manifest = json.dumps({"exports": {place: {"import": "./dist/index.js"} for place in places}})
    files = {"package.json": manifest, "dist/index.js": "export const at = 1;", f"assets/{name}.zst": name,
             **{path: f"{name}/{path}" for path in PACKED.get(name, ())},
             **({"assets/NotoSerifSC-Regular.otf.zst": name} if name == "fonts-cjk" else {})}
    held = io.BytesIO()
    with tarfile.open(fileobj=held, mode="w:gz") as archive:
        for path, text in files.items():
            info = tarfile.TarInfo(f"package/{path}")
            info.size = len(text)
            archive.addfile(info, io.BytesIO(text.encode()))
    return held.getvalue()


def word(*paragraphs, font="Calibri"):
    body = "".join(f'<w:p><w:r><w:rPr><w:rFonts w:ascii="{font}" w:hAnsi="{font}" w:eastAsia="{font}"/></w:rPr>'
                   f"<w:t>{text}</w:t></w:r></w:p>" for text in paragraphs)
    held = io.BytesIO()
    with zipfile.ZipFile(held, "w") as archive:
        archive.writestr("[Content_Types].xml", f'<Types xmlns="{PACKAGE}/content-types"><Default Extension="rels" '
                         'ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" '
                         'ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>'
                         "</Types>")
        archive.writestr("_rels/.rels", f'<Relationships xmlns="{PACKAGE}/relationships"><Relationship Id="r" '
                         f'Type="{OFFICE}" Target="word/document.xml"/></Relationships>')
        archive.writestr("word/document.xml", f'<w:document xmlns:w="{WORD}"><w:body>{body}<w:p><w:bookmarkStart '
                         'w:id="1" w:name="last"/><w:r><w:t>End</w:t></w:r><w:bookmarkEnd w:id="1"/></w:p></w:body>'
                         "</w:document>")
    return held.getvalue()


def packed(files):
    held = io.BytesIO()
    with zipfile.ZipFile(held, "w") as archive:
        for name, content in files.items():
            archive.writestr(name, content)
    return held.getvalue()


def relations(*targets):
    return f'<Relationships xmlns="{PACKAGE}/relationships">' + "".join(
        f'<Relationship Id="r{at}" Type="{RELATIONS}/{kind}" Target="{target}"/>'
        for at, (kind, target) in enumerate(targets)) + "</Relationships>"


def deck(*slides):
    drawing = "http://schemas.openxmlformats.org/drawingml/2006/main"
    names = (f'xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="{drawing}" '
             f'xmlns:r="{RELATIONS}" xmlns:c="{drawing[:-4]}chart"')
    place = '<a:xfrm><a:off x="0" y="0"/><a:ext cx="4000000" cy="2000000"/></a:xfrm>'

    def text(value):
        return (f'<p:sp><p:nvSpPr><p:cNvPr id="2" name="t"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr>{place}</p:spPr>'
                f"<p:txBody><a:bodyPr/><a:p><a:r><a:t>{value}</a:t></a:r></a:p></p:txBody></p:sp>")

    picture = ('<p:pic><p:nvPicPr><p:cNvPr id="3" name="p"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill>'
               f'<a:blip r:embed="r0"/></p:blipFill><p:spPr>{place}</p:spPr></p:pic>')
    chart = ('<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="4" name="c"/><p:cNvGraphicFramePr/><p:nvPr/>'
             f'</p:nvGraphicFramePr>{place.replace("a:xfrm", "p:xfrm")}<a:graphic><a:graphicData uri="{drawing[:-4]}chart">'
             '<c:chart r:id="r1"/></a:graphicData></a:graphic></p:graphicFrame>')
    files = {"_rels/.rels": relations(("officeDocument", "ppt/presentation.xml")),
             "ppt/_rels/presentation.xml.rels": relations(*(("slide", f"slide{at}.xml") for at in range(len(slides)))),
             "ppt/presentation.xml": f'<p:presentation {names}><p:sldIdLst>' + "".join(
                 f'<p:sldId id="{256 + at}" r:id="r{at}"/>' for at in range(len(slides))) +
             '</p:sldIdLst><p:sldSz cx="9144000" cy="6858000"/></p:presentation>',
             "ppt/media/a.png": PIXEL,
             "ppt/chart.xml": f'<c:chartSpace {names}><c:chart><c:title><c:tx><c:rich><a:p><a:r><a:t>\ub9e4\ucd9c</a:t></a:r></a:p>'
                              "</c:rich></c:tx></c:title><c:plotArea><c:barChart/></c:plotArea></c:chart></c:chartSpace>",
             "[Content_Types].xml": f'<Types xmlns="{PACKAGE}/content-types"/>'}
    for at, value in enumerate(slides):
        files[f"ppt/slide{at}.xml"] = f"<p:sld {names}><p:cSld><p:spTree>{text(value)}{picture}{chart}</p:spTree></p:cSld></p:sld>"
        files[f"ppt/_rels/slide{at}.xml.rels"] = relations(("image", "media/a.png"), ("chart", "chart.xml"))
    return packed(files)


def book(**sheets):
    names = f'xmlns="{SHEET}" xmlns:r="{RELATIONS}"'
    files = {"_rels/.rels": relations(("officeDocument", "xl/workbook.xml")),
             "xl/_rels/workbook.xml.rels": relations(*(("worksheet", f"{name}.xml") for name in sheets)),
             "xl/workbook.xml": f"<workbook {names}><sheets>" + "".join(
                 f'<sheet name="{name}" sheetId="{at + 1}" r:id="r{at}"/>' for at, name in enumerate(sheets)) + "</sheets></workbook>",
             "[Content_Types].xml": f'<Types xmlns="{PACKAGE}/content-types"/>'}
    for name, cells in sheets.items():
        rows = "".join(f'<row r="{at}"{" hidden=%s1%s" % (chr(34), chr(34)) if value == "Hidden" else ""}>'
                       f'<c r="A{at}" t="inlineStr"><is><t>{value}</t></is></c></row>' for at, value in enumerate(cells, 1))
        files[f"xl/{name}.xml"] = f"<worksheet {names}><sheetData>{rows}</sheetData></worksheet>"
    return packed(files)


class OfficeViewer(unittest.TestCase):
    def viewed(self, document, kind="docx"):
        folder = self.enterContext(tempfile.TemporaryDirectory())
        done = subprocess.run(["node", ROOT / "tests/office_worker.mjs", folder, kind], input=document, capture_output=True,
                              timeout=120)
        self.assertEqual(done.returncode, 0, done.stderr.decode())
        return json.loads(done.stdout)

    @unittest.skipUnless((ENGINE / "docx.pack").is_file(), "needs the installed Office viewer")
    def test_the_word_worker_only_reads_and_gives_out_pixels_text_and_sizes(self):
        seen = self.viewed(word(*(f"Clause {at}. " + "The tenant pays on time. " * 12 for at in range(300))))
        said = {name: reply.get("value") for name, reply in seen["said"].items()}
        self.assertTrue(all(reply["ok"] for reply in seen["said"].values()), seen["said"])
        self.assertLess({"insertText", "deleteRange", "materializeDocx", "encodeState", "undo"}, set(seen["offered"]))
        self.assertEqual(seen["answered"], [])
        self.assertLessEqual(set(seen["used"]), WORD_READS)
        self.assertTrue(seen["unchanged"])
        self.assertTrue(said["open"]["loading"])
        self.assertGreater(len(said["layout"]["pages"]), len(said["open"]["pages"]))
        self.assertEqual({key for page in said["layout"]["pages"] for key in page}, {"width", "height"})
        self.assertEqual(said["paint"], {"bitmap": "pixels", "vectors": []})
        self.assertIn("Clause", "".join(span["text"] for span in said["text"]))
        self.assertLessEqual({key for span in said["text"] for key in span},
                             {"text", "left", "top", "size", "transform", "dir", "link", "title", "after"})
        self.assertEqual(said["bookmark"].keys(), {"index", "y"})

    @unittest.skipUnless((ENGINE / "pptx.pack").is_file(), "needs the installed Office viewer")
    def test_the_slide_worker_draws_every_slide_with_its_text_and_picture(self):
        seen = self.viewed(deck("First", "Second", "Third"), "pptx")
        self.assertEqual(len(seen["shown"]), 3)
        for slide, text in zip(seen["shown"], ("First", "Second", "Third")):
            self.assertLessEqual({text, "[picture]", "\ub9e4"}, set(slide))
        self.assertTrue(any(name.startswith("NotoSansKR") for name in seen["asked"]), seen["asked"])

    @unittest.skipUnless((ENGINE / "xlsx.pack").is_file(), "needs the installed Office viewer")
    def test_the_sheet_worker_draws_every_shown_row_of_every_sheet(self):
        seen = self.viewed(book(One=["North", "Hidden", "South"], Two=["West"]), "xlsx")
        self.assertEqual([[text for text in sheet if not text.isdigit() and len(text) > 1] for sheet in seen["shown"]],
                         [["One", "North", "South"], ["Two", "West"]])

    @unittest.skipUnless((ENGINE / "docx.pack").is_file(), "needs the installed Office viewer")
    def test_a_document_loads_only_the_faces_its_text_needs(self):
        cjk = re.compile("Noto(Sans|Serif)(SC|TC|JP|KR)")
        for text, font, wanted in (("Plain text", "Calibri", set()), ("\u65e5\u672c\u8a9e\u306e\u6587", "Calibri", {"NotoSansJP"}),
                                   ("\ud55c\uad6d\uc5b4", "Calibri", {"NotoSansKR"}), ("\u4e2d\u6587", "SimSun", {"NotoSansSC"})):
            faces = {face.split("-")[0] for face in self.viewed(word(text, font=font))["asked"] if cjk.match(face)}
            self.assertEqual(faces, wanted, text)

    def test_chinese_in_a_serif_face_is_drawn_with_the_one_of_the_system_where_there_is_one(self):
        sans = [["SimSun", "Noto Sans SC", "all"], ["PMingLiU", "Noto Sans TC", "all"]]
        serif = ["SimSun", 'local("STSongti-SC-Regular")', [False, True, True]]
        for system, wanted in (("with", [*sans, serif]), ("without", sans)):
            done = subprocess.run(["node", "--input-type=module", "-e", SERIF_FACES, (ENGINE.parent / "viewer").as_uri(), system],
                                  check=True, text=True, capture_output=True)
            self.assertCountEqual(json.loads(done.stdout), wanted)

    @unittest.skipUnless((ENGINE / "docx.pack").is_file(), "needs the installed Office viewer")
    def test_the_engines_import_no_network_file_or_bridge_call(self):
        done = subprocess.run(["node", "--input-type=module", "-e", WASM_IMPORTS, *ENGINE.glob("*.pack")], check=True,
                              text=True, capture_output=True)
        names = {re.sub(r"^__wbg_(.*?)_?[0-9a-f]{16}$", r"\1", name) for name in json.loads(done.stdout)}
        own = {name for name in names if "__wbindgen_" in name}
        self.assertLessEqual(names - own, CLOCK | CHANCE | VALUES)

    def installer(self):
        root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        for name in ("scripts/install-viewers.mjs", "scripts/locked-download.mjs"):
            (root / name).parent.mkdir(parents=True, exist_ok=True)
            shutil.copy(ROOT / name, root / name)
        office = root / "liquid/app/assets/office"
        (office.parent / "previews").mkdir(parents=True)
        for part in ("engine", "fonts"):
            (office / part).mkdir(parents=True)
            (office / part / "LICENSE").write_text(part)
        archives = {f"/{name}.tgz": package(name) for name in PACKAGES}
        (root / "liquid/viewers.lock").write_text("".join(
            f"{full} 1 https://packages.invalid/{name}.tgz "
            f"{base64.b64encode(hashlib.sha512(archives[f'/{name}.tgz']).digest()).decode()}\n" for name, full in PACKAGES.items()))
        served = json.dumps({path: base64.b64encode(data).decode() for path, data in archives.items()})
        answers = {"whole": f"const held = {served}; globalThis.fetch = async (url) => "
                            "new Response(Buffer.from(held[new URL(url).pathname], 'base64'))", **ANSWERS}
        for name, answer in answers.items():
            (root / f"{name}.mjs").write_text(answer)

        def start(answer="whole"):
            run = subprocess.Popen(["node", "--import", (root / f"{answer}.mjs").as_uri(), root / "scripts/install-viewers.mjs"],
                                   text=True, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
            self.addCleanup(run.communicate)
            self.addCleanup(run.kill)
            return run

        def install(answer="whole"):
            run = start(answer)
            said = run.communicate(timeout=60)[1]
            return run.returncode, said

        def files():
            return {Path(os.path.relpath(path, office)).as_posix(): path.read_bytes()
                    for path in office.parent.rglob("*") if path.is_file()}
        return office, start, install, files

    def test_a_failed_download_keeps_what_was_installed_and_says_why(self):
        office, _, install, files = self.installer()
        for installs in (False, True):
            if installs:
                self.assertEqual(install(), (0, ""))
                (office / "engine/docx.pack").write_bytes(b"changed")
            before = files()
            for answer, reason in REASONS.items():
                failed, said = install(answer)
                self.assertNotEqual(failed, 0)
                self.assertIn(reason, said)
                self.assertEqual(files(), before)

    def test_an_installation_is_whole_and_repaired_when_a_file_is_missing_or_changed(self):
        office, _, install, files = self.installer()
        self.assertEqual(install(), (0, ""))
        whole = files()
        self.assertEqual(set(whole), {"engine/LICENSE", "engine/installed.txt", "engine/docx.pack", "engine/xlsx.pack", "engine/pptx.pack",
                                      "fonts/LICENSE", "fonts/fonts.zst", "fonts/fonts-latin.zst", "fonts/fonts-cjk.zst", "../previews/pele.js"})
        self.assertEqual(whole["../previews/pele.js"], b"pele/dist/pele.global.js")
        self.assertEqual(install("offline"), (0, ""))
        inputs_only = b"".join(whole["engine/installed.txt"].splitlines(keepends=True)[:2])
        for damage in ({"fonts/fonts-cjk.zst": None}, {"engine/xlsx.pack": b"changed"},
                       {"../previews/pele.js": None}, {"../previews/pele.js": b"changed"},
                       {"engine/installed.txt": inputs_only},
                       {path: inputs_only if path.endswith(".txt") else None for path in whole if not path.endswith("LICENSE")}):
            for path, content in damage.items():
                (office / path).write_bytes(content) if content else (office / path).unlink()
            self.assertNotEqual(install("offline")[0], 0)
            self.assertEqual(install(), (0, ""))
            self.assertEqual(files(), whole)

    def test_an_installation_removes_only_what_an_earlier_one_installed(self):
        office, _, install, files = self.installer()
        self.assertEqual(install(), (0, ""))
        whole = files()
        own = {"fonts/own.zst": b"own", "../previews/own.js": b"own", "../../../own.txt": b"own"}
        for path, content in {**own, "fonts/earlier.zst": b"old"}.items():
            (office / path).write_bytes(content)
        self.assertEqual(install("offline"), (0, ""))
        with (office / "engine/installed.txt").open("a") as inventory:
            for path in ("fonts/earlier.zst", "fonts/LICENSE", "../previews/own.js", "../../../own.txt", "fonts/../../../../own.txt"):
                inventory.write(f"{'0' * 64}  {path}\n")
        self.assertEqual(install(), (0, ""))
        self.assertEqual(files(), {**whole, "fonts/own.zst": b"own", "../previews/own.js": b"own"})
        self.assertEqual((office / "../../../own.txt").read_bytes(), b"own")

    def test_an_installation_creates_the_folders_it_needs(self):
        office, _, install, files = self.installer()
        self.assertEqual(install(), (0, ""))
        whole = {path: content for path, content in files().items() if not path.endswith("LICENSE")}
        for folder in (office, office.parent / "previews"):
            shutil.rmtree(folder)
        self.assertEqual(install(), (0, ""))
        self.assertEqual(files(), whole)

    def test_installers_that_run_at_once_or_are_killed_leave_one_whole_installation(self):
        office, start, install, files = self.installer()
        self.assertEqual(install(), (0, ""))
        whole = files()
        for alive in range(5):
            (office / "fonts/fonts.zst").unlink()
            running = [start() for _ in range(4)]
            for killed in running[alive:]:
                time.sleep(0.05)
                killed.kill()
            for run in running[:alive]:
                self.assertEqual((run.communicate(timeout=60)[1], run.returncode), ("", 0))
            self.assertEqual(install(), (0, ""))
            self.assertEqual(files(), whole)

    def test_an_input_changed_while_it_installs_is_not_taken_for_installed(self):
        office, start, install, files = self.installer()
        lock = office / "../../../viewers.lock"
        changed = f"const from = globalThis.fetch; let first = true; globalThis.fetch = async (url) => {{ if (first) " \
                  f"(await import('node:fs')).appendFileSync({json.dumps(str(lock.resolve()))}, '# later\\n'); first = false; return from(url); }}"
        root = office.parents[3]
        (root / "changing.mjs").write_text((root / "whole.mjs").read_text() + ";" + changed)
        self.assertEqual(install("changing"), (0, ""))
        self.assertNotEqual(install("offline")[0], 0)
        self.assertEqual(install(), (0, ""))
        self.assertEqual(install("offline"), (0, ""))

    @unittest.skipUnless(sys.platform == "darwin" and APP.is_dir(), "needs the built macOS app")
    def test_the_app_ships_the_viewer_with_its_licenses(self):
        for name in ("engine/docx.pack", "engine/xlsx.pack", "engine/pptx.pack", "engine/LICENSE", "fonts/Carlito-Regular.ttf.zst",
                     "fonts/LICENSE", "viewer/spreadsheet.js", "viewer/LICENSE"):
            self.assertGreater((BUNDLED / name).stat().st_size, 0, name)


if __name__ == "__main__":
    unittest.main()
