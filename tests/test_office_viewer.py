import io
import json
import re
import shutil
import subprocess
import sys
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
    "globalThis.fetch = async () => { throw new TypeError('offline') }": "download https://registry.npmjs.org/"}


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

    def test_a_forged_or_missing_download_installs_nothing_and_says_why(self):
        root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        for name in ("scripts/install-office-viewer.mjs", "scripts/locked-download.mjs", "liquid/office.lock"):
            (root / name).parent.mkdir(parents=True, exist_ok=True)
            shutil.copy(ROOT / name, root / name)
        office = root / "liquid/app/assets/office"
        (office / "engine").mkdir(parents=True)
        for answer, reason in ANSWERS.items():
            done = subprocess.run(["node", "--import", f"data:text/javascript,{answer}",
                                   root / "scripts/install-office-viewer.mjs"], text=True, capture_output=True, timeout=60)
            self.assertNotEqual(done.returncode, 0)
            self.assertIn(reason, done.stderr)
            self.assertEqual([path for path in office.rglob("*") if path.is_file()], [])

    @unittest.skipUnless(sys.platform == "darwin" and APP.is_dir(), "needs the built macOS app")
    def test_the_app_ships_the_viewer_with_its_licenses(self):
        for name in ("engine/docx.pack", "engine/xlsx.pack", "engine/pptx.pack", "engine/LICENSE", "fonts/Carlito-Regular.ttf.zst",
                     "fonts/LICENSE", "viewer/spreadsheet.js", "viewer/LICENSE"):
            self.assertGreater((BUNDLED / name).stat().st_size, 0, name)


if __name__ == "__main__":
    unittest.main()
