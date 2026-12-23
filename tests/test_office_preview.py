import base64
import io
import json
import re
import subprocess
import unittest
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
PREVIEWS = ROOT / "liquid/app/assets/previews"
SCRIPTS = "unpack crypt xml external_url image_size document_xml open_document_lock open_document rich_text workbook word_parts office_lock office_archive"
LOCKED = ROOT / "tests/fixtures/locked"
PROGRAM = """
import { readFileSync } from 'node:fs';
const source = process.argv.slice(1).map((path) => readFileSync(path, 'utf8')).join('\\n');
const { prepareOffice, openDocument, openRichText, readZip } =
  new Function(`${source};return { prepareOffice, openDocument, openRichText, readZip }`)();
const results = JSON.parse(readFileSync(0, 'utf8')).map(({ kind, data, password }) => {
  const bytes = new Uint8Array(Buffer.from(data, 'base64'));
  try {
    if (kind === 'rtf') return openRichText(bytes);
    if (kind.startsWith('od')) return openDocument(bytes, kind, password);
    const { bytes: prepared, truncated, view } = prepareOffice(bytes, kind, password);
    const parts = readZip(prepared).map((entry) => [entry.path, new TextDecoder().decode(entry.read(null, 1e8, 1e8))]);
    return { truncated, view, parts: Object.fromEntries(parts) };
  } catch (cause) {
    if (!cause.code) throw cause;
    return cause.code;
  }
});
console.log(JSON.stringify(results));
"""
NAMES = " ".join(f'xmlns:{prefix}="urn:oasis:names:tc:opendocument:xmlns:{name}:1.0"' for prefix, name in (
    ("office", "office"), ("style", "style"), ("table", "table"), ("text", "text"), ("draw", "drawing"),
    ("fo", "xsl-fo-compatible"), ("svg", "svg-compatible"), ("presentation", "presentation"),
)) + ' xmlns:xlink="http://www.w3.org/1999/xlink"'
PIXEL = base64.b64decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==")
SHEET = "http://schemas.openxmlformats.org/spreadsheetml/2006/main"
RELATIONS = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
WORD = "http://schemas.openxmlformats.org/wordprocessingml/2006/main"


def opened(*files):
    paths = [str(PREVIEWS / f"{name}.js") for name in SCRIPTS.split()]
    cases = [{"password": None, **case, "data": base64.b64encode(case["data"]).decode()} for case in files]
    result = subprocess.run(["node", "--input-type=module", "-e", PROGRAM, *paths], check=True, encoding="utf-8",
                            capture_output=True, input=json.dumps(cases))
    return json.loads(result.stdout)


def packed(files):
    held = io.BytesIO()
    with zipfile.ZipFile(held, "w", zipfile.ZIP_DEFLATED) as archive:
        for name, content in files.items():
            archive.writestr(name, content)
    return held.getvalue()


def document(kind, body, styles="", files=None, prolog=""):
    tag = {"odt": "text", "ods": "spreadsheet", "odp": "presentation"}[kind]
    content = (f'<?xml version="1.0"?>{prolog}<office:document-content {NAMES}><office:automatic-styles>{styles}</office:automatic-styles>'
               f"<office:body><office:{tag}>{body}</office:{tag}></office:body></office:document-content>")
    return {"kind": kind, "data": packed({"content.xml": content, **(files or {})})}


def pages(*files):
    return [[page["html"] for page in result["pages"]] for result in opened(*files)]


def workbook(sheet, files=None):
    return {"kind": "xlsx", "data": packed({
        "[Content_Types].xml": '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"/>',
        "xl/workbook.xml": f'<workbook xmlns="{SHEET}" xmlns:r="{RELATIONS}"><sheets><sheet name="One" sheetId="1" r:id="a"/></sheets></workbook>',
        "xl/_rels/workbook.xml.rels": '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
                                      f'<Relationship Id="a" Type="{RELATIONS}/worksheet" Target="worksheets/one.xml"/></Relationships>',
        "xl/worksheets/one.xml": f'<worksheet xmlns="{SHEET}">{sheet}</worksheet>',
        **(files or {}),
    })}


def word(body, files=None):
    return {"kind": "docx", "data": packed({
        "[Content_Types].xml": '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
                               '<Default Extension="xml" ContentType="application/xml"/></Types>',
        "word/document.xml": f'<w:document xmlns:w="{WORD}" xmlns:r="{RELATIONS}"><w:body>{body}</w:body></w:document>',
        **(files or {}),
    })}


class OfficePreviewTests(unittest.TestCase):
    def test_text_documents_keep_structure_and_marks(self):
        styles = (
            '<style:style style:name="B" style:family="text"><style:text-properties fo:font-weight="bold" style:text-underline-style="solid"/></style:style>'
            '<style:style style:name="H" style:family="text"><style:text-properties text:display="none"/></style:style>'
            '<text:list-style style:name="L"><text:list-level-style-number text:level="1" style:num-format="i" style:num-suffix=")"/></text:list-style>')
        body = (
            '<text:h text:outline-level="2">Plan &amp; goal</text:h>'
            '<text:p>One <text:span text:style-name="B">bold</text:span><text:span text:style-name="H">secret</text:span>'
            '<text:s text:c="3"/>end<text:line-break/>&lt;script&gt;alert(1)&lt;/script&gt;</text:p>'
            '<text:list text:style-name="L"><text:list-item text:start-value="4"><text:p>four</text:p></text:list-item></text:list>'
            '<text:p>Note<text:note><text:note-citation>1</text:note-citation><text:note-body><text:p>below</text:p></text:note-body></text:note></text:p>'
            '<table:table><table:table-row><table:table-cell table:number-columns-repeated="2"><text:p>x</text:p></table:table-cell></table:table-row></table:table>')
        self.assertEqual(pages(document("odt", body, styles)), [[
            "<h2>Plan &amp; goal</h2>"
            "<p>One <span><strong><u>bold</u></strong></span><span data-odf-whitespace>   </span>end<br>&lt;script&gt;alert(1)&lt;/script&gt;</p>"
            '<ol type="i"><li value="4" data-odf-prefix="" data-odf-suffix=")" data-odf-format="i"><p>four</p></li></ol>'
            "<p>Note<sup>1</sup></p><table><tr><td><p>x</p></td><td><p>x</p></td></tr></table><hr><p><sup>1</sup>below</p>"
        ]])

    def test_pictures_come_only_from_the_file_and_stay_within_their_limits(self):
        frame = '<text:p><draw:frame><svg:title>Map</svg:title><draw:image xlink:href="{}"/></draw:frame></text:p>'
        huge = PIXEL[:16] + (60000).to_bytes(4, "big") * 2 + PIXEL[24:]
        files = {"Pictures/a.png": PIXEL, "Pictures/huge.png": huge, "Pictures/b.svg": "<svg/>"}
        cases = ["Pictures/a.png", "https://remote.invalid/a.png", "../a.png", "Pictures/huge.png", "Pictures/b.svg", "file:///etc/passwd"]
        shown = pages(*(document("odt", frame.format(target), files=files) for target in cases))
        self.assertEqual(shown[0], [f'<p><img src="data:image/png;base64,{base64.b64encode(PIXEL).decode()}" alt="Map"></p>'])
        self.assertEqual(shown[1:], [["<p></p>"]] * 5)

    def test_slides_keep_their_names_and_leave_out_notes_and_hidden_layers(self):
        layers = f'<office:document-styles {NAMES}><office:master-styles><draw:layer-set><draw:layer draw:name="off" draw:display="none"/></draw:layer-set></office:master-styles></office:document-styles>'
        slide = ('<draw:page draw:name="Start"><draw:frame><draw:text-box><text:p>Slide <text:page-number>&lt;number&gt;</text:page-number></text:p>'
                 '</draw:text-box></draw:frame><draw:frame draw:layer="off"><draw:text-box><text:p>hidden</text:p></draw:text-box></draw:frame>'
                 '<presentation:notes><text:p>speaker</text:p></presentation:notes></draw:page><draw:page/>')
        shown, = opened(document("odp", slide, files={"styles.xml": layers}))
        self.assertEqual(shown, {"type": "document", "navigation": "slide", "pages": [
            {"title": "Start", "html": "<p>Slide 1</p>"}, {"title": None, "html": ""}]})

    def test_sheets_show_values_with_their_own_row_and_column_places(self):
        cell = '<table:table-cell{}><text:p>{}</text:p></table:table-cell>'
        body = (
            '<table:table table:name="Costs"><table:table-column/><table:table-column table:visibility="collapse"/><table:table-column/>'
            f'<table:table-row>{cell.format("", "a")}{cell.format("", "hidden")}{cell.format("", "c")}</table:table-row>'
            f'<table:table-row table:visibility="filter">{cell.format("", "filtered")}</table:table-row>'
            '<table:table-row table:number-rows-repeated="2"><table:table-cell office:value-type="float" office:value="12.5"/></table:table-row>'
            '<table:table-row table:number-rows-repeated="1048000"><table:table-cell table:number-columns-repeated="16384"/></table:table-row></table:table>'
            f'<table:table><table:table-row table:number-rows-repeated="900">{cell.format(" table:number-columns-repeated=" + chr(34) + "60" + chr(34), "x")}</table:table-row></table:table>')
        shown, = opened(document("ods", body))
        costs, wide = shown["sheets"]
        self.assertEqual(costs, {"name": "Costs", "rows": [["a", "c"], ["12.5"], ["12.5"]], "numbers": [0, 2, 3], "columns": [0, 2], "truncated": False})
        self.assertEqual((len(wide["rows"]), len(wide["rows"][0]), wide["truncated"], wide["name"]), (500, 50, True, None))

    def test_hostile_documents_are_refused(self):
        deep = "<text:span>" * 150 + "x" + "</text:span>" * 150
        rows = '<table:table-row table:number-rows-repeated="{}"><table:table-cell table:number-columns-repeated="500"><text:p>' + "y" * 900 + "</text:p></table:table-cell></table:table-row>"
        cases = [
            document("odt", "<text:p>&a;</text:p>", prolog='<!DOCTYPE x [<!ENTITY a "aaaa">]>'),
            document("odt", f"<text:p>{deep}</text:p>"),
            document("odt", "<text:p/>" * 100001),
            document("odt", f'<table:table>{rows.format(500)}</table:table>'),
            document("odt", f'<table:table>{rows.format("many")}</table:table>'),
            document("ods", f'<table:table>{rows.format(500)}</table:table>'),
            document("ods", ""),
            document("odp", "<draw:page/>" * 501),
            {"kind": "odt", "data": packed({"mimetype": "x"})},
            {"kind": "odt", "data": packed({"content.xml": "<a>" + " " * (9 * 1024 * 1024) + "</a>"})},
            {"kind": "odt", "data": b"PK\x03\x04 nothing"},
        ]
        self.assertEqual(opened(*cases), [
            "xml-invalid", "xml-too-deep", "xml-too-much-content", "rendered-too-large", "repeated-content-invalid", "ods-too-much-text",
            "ods-sheet-count", "odf-page-count", "odf-no-content", "office-too-large-expanded", "zip-unreadable"])

    def test_rich_text_shows_text_marks_pages_and_notes(self):
        text = (r"{\rtf1\ansi\ansicpg1252{\fonttbl{\f0 Arial;}}{\*\generator hidden}Caf\'e9 \b bold\b0  <x> \u8364?{\footnote\chftn  note}"
                r"\par{\pict 89504e47}\cell\row\page{\field{\*\fldinst HYPERLINK}{\fldrslt link}}}")
        self.assertEqual(pages({"kind": "rtf", "data": text.encode()}), [[
            "<p data-rtf-whitespace>Café <strong>bold</strong> &lt;x&gt; €<br>\t<br></p><hr><p data-rtf-whitespace><sup>0</sup> note</p>",
            "<p data-rtf-whitespace>link</p>"]])
        self.assertEqual(opened(*({"kind": "rtf", "data": data} for data in (
            b"plain", rb"{\rtf1 open", b"{\\rtf1 " + b"{" * 200, b"{\\rtf1 " + rb"\page" * 600 + b"}", rb"{\rtf1 \bin99999999 x}"))),
            ["rtf-invalid", "rtf-damaged", "rtf-too-deep", "rtf-too-many-pages", "rtf-binary-data"])

    def test_a_document_with_a_stray_byte_behind_it_opens_as_the_document_alone(self):
        clean = word("<w:p/>")
        stray, two_ends = ({**clean, "data": clean["data"] + tail} for tail in (b"\n", clean["data"][-22:] + b"\n"))
        whole, opens, refused = opened(clean, stray, two_ends)
        self.assertEqual(opens, whole)
        self.assertIn("word/document.xml", opens["parts"])
        self.assertEqual(refused, "zip-unreadable")

    def test_locked_files_open_only_with_their_password(self):
        cases = [{"kind": name[-4:].strip("."), "data": (LOCKED / name).read_bytes(), "password": password}
                 for name in ("locked.docx", "standard.docx", "locked.odt") for password in (None, "wrong", "open me")]
        shown = opened(*cases)
        self.assertEqual([shown[at] for at in (0, 1, 3, 4, 6, 7)], ["password-required", "password-incorrect"] * 3)
        self.assertIn("Unlocked Word", shown[2]["parts"]["word/document.xml"])
        self.assertIn("Unlocked Word", shown[5]["parts"]["word/document.xml"])
        self.assertEqual(shown[8]["pages"], [{"title": None, "html": "<p>Unlocked Writer</p>"}])

    def test_workbooks_are_bounded_before_the_viewer_reads_them(self):
        row = '<row r="{0}"><c r="A{0}"><v>1</v></c></row>'
        good, far, many, odd, entity = opened(
            workbook(f"<sheetData>{row.format(1)}</sheetData>"),
            workbook('<sheetData><row r="1"><c r="A1"><v>7</v></c><c r="XFD1"><v>1</v></c></row></sheetData>'),
            workbook(f'<sheetData>{"".join(row.format(at) for at in range(1, 250100))}</sheetData>'),
            workbook('<sheetData><row r="1"><c r="nowhere"><v>1</v></c></row></sheetData>'),
            workbook("<sheetData/>", {"xl/styles.xml": '<!DOCTYPE a [<!ENTITY b "c">]><styleSheet/>'}))
        self.assertFalse(good["truncated"])
        self.assertEqual(good["view"]["digitWidth"], 7)
        self.assertTrue(far["truncated"])
        self.assertEqual(re.findall('<c r="([^"]+)"><v>([^<]*)', far["parts"]["xl/worksheets/one.xml"]), [("A1", "7")])
        self.assertEqual(many, "workbook-too-many-rows")
        self.assertEqual(odd, "workbook-cell-coordinates")
        self.assertIn(entity, ("office-xml-declarations", "xml-invalid"))

    def test_word_documents_are_bounded_before_the_viewer_reads_them(self):
        paragraph = "<w:p><w:r><w:t>text</w:t></w:r></w:p>"
        good, long, climbing, none = opened(
            word(paragraph), word(paragraph * 150000), word(paragraph, {"word\\evil.xml": "<a/>"}),
            {"kind": "docx", "data": packed({"a.txt": "x"})})
        self.assertFalse(good["truncated"])
        self.assertIn("<w:t>text</w:t>", good["parts"]["word/document.xml"])
        self.assertTrue(long["truncated"])
        self.assertEqual(long["parts"]["word/document.xml"].count(paragraph), 50_000)
        self.assertTrue(long["parts"]["word/document.xml"].endswith(f"{paragraph}</w:body></w:document>"))
        self.assertEqual((climbing, none), ("word-limited-archive-paths", "office-not-open-xml"))

    def test_a_word_document_keeps_no_way_out_but_web_and_mail_links(self):
        kept = ("https://example.com/a", "mailto:a@example.com")
        away = [("hyperlink", target) for target in (*kept, "javascript:alert(1)", "file:///etc/passwd")]
        away += [(role, "http://127.0.0.1/x") for role in ("image", "attachedTemplate", "oleObject", "subDocument")]
        links = "".join(f'<Relationship Id="r{at}" Type="{RELATIONS}/{role}" Target="{target}" TargetMode="External"/>'
                        for at, (role, target) in enumerate(away))
        shown, = opened(word("<w:p/>", {"word/_rels/document.xml.rels":
            f'<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{links}</Relationships>'}))
        left = shown["parts"]["word/_rels/document.xml.rels"]
        self.assertEqual(tuple(re.findall('Target="([^"]*)"', left)), kept)


if __name__ == "__main__":
    unittest.main()
