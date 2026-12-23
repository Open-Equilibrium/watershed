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


class OfficeViewer(unittest.TestCase):
    def viewed(self, document):
        folder = self.enterContext(tempfile.TemporaryDirectory())
        done = subprocess.run(["node", ROOT / "tests/office_worker.mjs", folder], input=document, capture_output=True,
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
