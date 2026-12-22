import base64
import hashlib
import io
import json
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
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
CLOCK = {"now", "getTimezoneOffset"}
CHANCE = {"getRandomValues", "random"}
VALUES = {
    "Error", "call", "error", "get", "get_unchecked", "instanceof_Object", "instanceof_Uint8Array", "keys", "length",
    "new", "new_from_slice", "new_with_length", "prototypesetcall", "push", "set", "set_name", "static_accessor_GLOBAL",
    "static_accessor_GLOBAL_THIS", "static_accessor_SELF", "static_accessor_WINDOW", "warn"}
ANSWERS = {
    "globalThis.fetch = async () => new Response('forged')": "failed SHA-512 verification",
    "globalThis.fetch = async () => new Response('gone', { status: 404 })": "404",
    "globalThis.fetch = async () => { throw new TypeError('offline') }": "download https://packages.invalid/"}


PACKAGES = ("docx", "xlsx", "pptx", "fonts", "fonts-latin", "fonts-cjk")
PACKED = {
    "docx": ("dist/generated/edit/docx_edit_bg.wasm",), "xlsx": ("dist/generated/xlsx_wasm_lean_bg.wasm",),
    "pptx": ("dist/generated/pptx_wasm_lean_bg.wasm", "dist/generated/metafile_svg_wasm_bg.wasm"),
    "fonts": ("dist/decoder/fontpack.wasm",)}


def package(name):
    places = (".", "./editor", "./layout", "./layout/render", "./yrs", "./headless")
    manifest = json.dumps({"exports": {place: {"import": "./dist/index.js"} for place in places}})
    files = {"package.json": manifest, "dist/index.js": "export const at = 1;", f"assets/{name}.zst": name,
             **{path: path for path in PACKED.get(name, ())}}
    held = io.BytesIO()
    with tarfile.open(fileobj=held, mode="w:gz") as archive:
        for path, text in files.items():
            info = tarfile.TarInfo(f"package/{path}")
            info.size = len(text)
            archive.addfile(info, io.BytesIO(text.encode()))
    return held.getvalue()


def word(*paragraphs):
    body = "".join(f"<w:p><w:r><w:t>{text}</w:t></w:r></w:p>" for text in paragraphs)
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
        for text, wanted in (("Plain text", set()), ("\u65e5\u672c\u8a9e\u306e\u6587", {"NotoSansJP"}), ("\ud55c\uad6d\uc5b4", {"NotoSansKR"})):
            faces = {face.split("-")[0] for face in self.viewed(word(text))["asked"] if cjk.match(face)}
            self.assertEqual(faces, wanted, text)

    @unittest.skipUnless((ENGINE / "docx.pack").is_file(), "needs the installed Office viewer")
    def test_the_engines_import_no_network_file_or_bridge_call(self):
        done = subprocess.run(["node", "--input-type=module", "-e", WASM_IMPORTS, *ENGINE.glob("*.pack")], check=True,
                              text=True, capture_output=True)
        names = {re.sub(r"^__wbg_(.*?)_?[0-9a-f]{16}$", r"\1", name) for name in json.loads(done.stdout)}
        own = {name for name in names if "__wbindgen_" in name}
        self.assertLessEqual(names - own, CLOCK | CHANCE | VALUES)

    def installer(self):
        root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        for name in ("scripts/install-office-viewer.mjs", "scripts/locked-download.mjs"):
            (root / name).parent.mkdir(parents=True, exist_ok=True)
            shutil.copy(ROOT / name, root / name)
        office = root / "liquid/app/assets/office"
        for part in ("engine", "fonts"):
            (office / part).mkdir(parents=True)
            (office / part / "LICENSE").write_text(part)
        archives = {f"/{name}.tgz": package(name) for name in PACKAGES}
        (root / "liquid/office.lock").write_text("".join(
            f"@betteroffice/{name} 1 https://packages.invalid/{name}.tgz "
            f"{base64.b64encode(hashlib.sha512(archives[f'/{name}.tgz']).digest()).decode()}\n" for name in PACKAGES))

        def install(answer=None):
            served = {path: base64.b64encode(data).decode() for path, data in archives.items()}
            answer = answer or f"const held = {json.dumps(served)}; globalThis.fetch = async (url) => " \
                "new Response(Buffer.from(held[new URL(url).pathname], 'base64'))"
            (root / "answer.mjs").write_text(answer)
            command = ["node", "--import", (root / "answer.mjs").as_uri(), root / "scripts/install-office-viewer.mjs"]
            return self.enterContext(subprocess.Popen(command, text=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE))

        def files():
            return {str(path.relative_to(office)): path.read_bytes() for path in office.rglob("*") if path.is_file()}
        return office, install, files

    def test_a_failed_download_keeps_what_was_installed_and_says_why(self):
        office, install, files = self.installer()
        before = files()
        for installs in (False, True):
            if installs:
                self.assertEqual(install().wait(60), 0)
                before = {**files(), "engine/docx.pack": b"changed"}
                (office / "engine/docx.pack").write_bytes(b"changed")
            for answer, reason in ANSWERS.items():
                failed = install(answer)
                self.assertIn(reason, failed.communicate(timeout=60)[1])
                self.assertNotEqual(failed.returncode, 0)
                self.assertEqual(files(), before)

    def test_an_installation_is_whole_and_repaired_when_a_file_is_missing_or_changed(self):
        office, install, files = self.installer()
        self.assertEqual(install().wait(60), 0)
        whole = files()
        self.assertEqual(set(whole), {"engine/LICENSE", "engine/installed.txt", "engine/docx.pack", "engine/xlsx.pack", "engine/pptx.pack",
                                      "fonts/LICENSE", "fonts/fonts.zst", "fonts/fonts-latin.zst", "fonts/fonts-cjk.zst"})
        offline = next(answer for answer in ANSWERS if "offline" in answer)
        self.assertEqual(install(offline).wait(60), 0)
        (office / "fonts/fonts-cjk.zst").unlink()
        self.assertNotEqual(install(offline).wait(60), 0)
        self.assertEqual(install().wait(60), 0)
        (office / "engine/xlsx.pack").write_bytes(b"changed")
        self.assertEqual(install().wait(60), 0)
        self.assertEqual(files(), whole)

    def test_installers_that_run_at_once_leave_one_whole_installation(self):
        office, install, files = self.installer()
        (office / ".install-claim").write_text("99999999")
        for _ in range(3):
            running = [install() for _ in range(4)]
            self.assertEqual([run.wait(60) for run in running], [0] * 4, [run.stderr.read() for run in running])
            self.assertEqual(len(files()), 9)
            (office / "fonts/fonts.zst").unlink()

    @unittest.skipUnless(sys.platform == "darwin" and APP.is_dir(), "needs the built macOS app")
    def test_the_app_ships_the_viewer_with_its_licenses(self):
        for name in ("engine/docx.pack", "engine/xlsx.pack", "engine/pptx.pack", "engine/LICENSE", "fonts/Carlito-Regular.ttf.zst",
                     "fonts/LICENSE", "viewer/spreadsheet.js", "viewer/LICENSE"):
            self.assertGreater((BUNDLED / name).stat().st_size, 0, name)


if __name__ == "__main__":
    unittest.main()
