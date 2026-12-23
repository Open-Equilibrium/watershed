import base64
import gzip
import io
import json
import random
import re
import struct
import subprocess
import tarfile
import unittest
import zipfile
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SCRIPTS = [ROOT / f"liquid/app/assets/previews/{name}.js" for name in ("unpack", "disk", "image_size", "archive")]
REFUSALS = set(re.findall("'([a-z0-9-]+)':", (ROOT / "liquid/app/lib/src/agent/preview_failure.dart").read_text()))
REFUSALS |= {"password-required", "password-incorrect"}
DISK_IMAGE = (ROOT / "tests/fixtures/small.dmg").read_bytes()
CRYPTO_ZIP = base64.b64decode(
    "UEsDBAoACQAAACmLll3tsXESGAAAAAwAAAAHAAAAaGlkLnR4dCNF9jkP+YhDLxrlRvSIBP52a3NVne2NaVBLBwjtsXESGAAAAAwAAABQSwECHgMKAAkA"
    "AAApi5Zd7bFxEhgAAAAMAAAABwAAAAAAAAABAAAApIEAAAAAaGlkLnR4dFBLBQYAAAAAAQABADUAAABNAAAAAAA=")
AES_ZIP = base64.b64decode(
    "UEsDBBQACQBjACiLll0AAAAAAAAAAAAAAAAHACsAaGlkLnR4dHV4CwABBPYBAAAEAAAAAAGZBwACAEFFAwgAVVQNAAdtpCprbqQqa22kKmvZgZ+/GQ+x"
    "wXhM/v1RBOzh5dFBl8T0jh9M5XGmw2EQ0vOQ1pnPO5aIVH9QSwcIAAAAACoAAAAMAAAAUEsBAhQDFAAJAGMAKIuWXQAAAAAqAAAADAAAAAcAIwAAAAAA"
    "AAAAAKSBAAAAAGhpZC50eHR1eAsAAQT2AQAABAAAAAABmQcAAgBBRQMIAFVUBQABbaQqa1BLBQYAAAAAAQABAFgAAACKAAAAAAA=")
PROGRAM = """
import { readFileSync } from 'node:fs';
import { createContext, runInContext } from 'node:vm';
const page = { body: { append() {} }, createElement: () => ({ decode: async () => {}, replaceChildren() {} }) };
const world = createContext({ TextDecoder, TextEncoder, atob, btoa, document: page, Blob, URL });
const source = process.argv.slice(1).map((path) => readFileSync(path, 'utf8')).join('\\n');
runInContext(source + ';Object.assign(globalThis, { startArchive, listing })', world);
const cases = JSON.parse(readFileSync(0, 'utf8'));
if (cases.listed) {
  const [count, length] = cases.listed;
  const entries = Array.from({ length: count }, (_, at) => ({ path: `${at}`.padEnd(length), size: 1, directory: false }));
  try {
    console.log(world.listing(entries).length);
  } catch (cause) {
    console.log(cause.code);
  }
  process.exit(0);
}
const results = [];
for (const { name, data, ranged, reads } of cases) {
  const file = new Uint8Array(Buffer.from(data, 'base64'));
  const told = [], waiting = [];
  let fetched = 0;
  let engine;
  const tell = (message) => {
    if (message.type === 'fetch') {
      fetched += message.length;
      const part = file.subarray(message.offset, message.offset + message.length);
      setTimeout(() => engine.fetched(message.id, ranged === 'lost' ? null : Buffer.from(part).toString('base64')));
    } else waiting.length ? waiting.shift()(message) : told.push(message);
  };
  const next = () => (told.length ? told.shift() : new Promise((resolve) => waiting.push(resolve)));
  engine = world.startArchive({ name, size: file.length, bytes: ranged ? null : file }, tell);
  const opened = await next();
  const contents = [];
  for (const [at, password] of opened.failed ? [] : reads ?? opened.entries.flatMap((entry, at) => (entry.directory ? [] : [[at, null]]))) {
    engine.read(at, password);
    contents.push(await next());
  }
  results.push({ ...opened, contents, fetched });
}
console.log(JSON.stringify(results));
"""


def preview(*files):
    cases = [{**case, "data": base64.b64encode(case["data"]).decode()} for case in files]
    result = subprocess.run(["node", "--input-type=module", "-e", PROGRAM, *map(str, SCRIPTS)], check=True, encoding="utf-8",
                            capture_output=True, input=json.dumps(cases))
    return json.loads(result.stdout)


def packed(files, method=zipfile.ZIP_DEFLATED):
    held = io.BytesIO()
    with zipfile.ZipFile(held, "w", method) as archive:
        for name, content in files:
            archive.writestr(zipfile.ZipInfo(name, (2026, 3, 4, 12, 30, 0)), content, method)
    return held.getvalue()


def renamed(name):
    extra = b"\1" + struct.pack("<I", zlib.crc32(b"a")) + name.encode()
    info = zipfile.ZipInfo("a")
    info.extra = struct.pack("<HH", 0x7075, len(extra)) + extra
    held = io.BytesIO()
    with zipfile.ZipFile(held, "w") as archive:
        archive.writestr(info, b"")
    return held.getvalue()


def tarred(files, kind=tarfile.PAX_FORMAT):
    held = io.BytesIO()
    with tarfile.open(fileobj=held, mode="w", format=kind) as archive:
        for name, content in files:
            info = tarfile.TarInfo(name)
            info.size, info.mtime = len(content), 1_772_627_400
            archive.addfile(info, io.BytesIO(content))
    return held.getvalue()


def listed(result):
    return {entry["path"]: entry["size"] for entry in result["entries"]}


def read(result):
    files = [entry["path"] for entry in result["entries"] if not entry.get("directory")]
    return {name: answer.get("failed") or base64.b64decode(answer["content"])
            for name, answer in zip(files, result["contents"], strict=True)}


class ArchivePreview(unittest.TestCase):
    def test_every_kind_reads_back_what_was_packed(self):
        noise = random.Random(7).randbytes(70_000)
        files = [("a.txt", b"plain"), ("dir/ü.log", b"line\n" * 9_000), ("dir/deep/noise.bin", noise), ("empty", b""),
                 ("n" * 180 + ".txt", b"long name")]
        kinds = {"deflated.zip": packed(files), "stored.jar": packed(files, zipfile.ZIP_STORED), "pax.tar": tarred(files),
                 "gnu.tar": tarred(files, tarfile.GNU_FORMAT), "all.tar.gz": gzip.compress(tarred(files)),
                 "all.tgz": gzip.compress(tarred(files)), "prefixed.zip": b"#!/bin/sh\n" * 50 + packed(files)}
        results = preview(*({"name": name, "data": data} for name, data in kinds.items()))
        for name, result in zip(kinds, results, strict=True):
            with self.subTest(name):
                self.assertEqual(read(result), dict(files))
                self.assertEqual(listed(result), {path: len(content) for path, content in files})
                self.assertTrue(result["entries"][0]["modified"].startswith("2026-03-04T12:30:00"))
        [single] = preview({"name": "notes.txt.gz", "data": gzip.compress(b"one") + gzip.compress(b"two")})
        self.assertEqual(read(single), {"notes.txt": b"onetwo"})

    def test_its_own_inflate_agrees_with_zlib(self):
        sample = b"".join(bytes([at % 251]) * (at % 40) for at in range(3_000)) + random.Random(1).randbytes(40_000)
        cases = []
        for level in (0, 1, 6, 9):
            for strategy in (zlib.Z_DEFAULT_STRATEGY, zlib.Z_HUFFMAN_ONLY, zlib.Z_RLE, zlib.Z_FIXED):
                pack = zlib.compressobj(level, zlib.DEFLATED, 31, 9, strategy)
                cases.append({"name": "sample.gz", "data": pack.compress(sample) + pack.flush()})
        for result in preview(*cases):
            self.assertEqual(read(result), {"sample": sample})

    def test_paths_never_climb_out(self):
        files = [("../../etc/passwd", b"1"), ("/root/x", b"2"), ("a/../../b", b"3"), ("..", b"4")]
        for result in preview({"name": "a.zip", "data": packed(files)}, {"name": "a.tar", "data": tarred(files)}):
            self.assertEqual(sorted(listed(result)), ["b", "etc/passwd", "root/x"])

    def test_a_few_bytes_behind_an_archive_are_cut_off_unless_they_hold_another_end(self):
        whole = packed([("a.txt", b"plain")])
        noted = whole[:-2] + struct.pack("<H", 4) + b"note"
        end = whole[-22:]
        tails = {b"\n": True, b"x" * 1024: True, b"x" * 1025: False, b"PK\5\6": False, b"xx" + end + b"x": False,
                 end[:21] + b"\1": False}
        cases = [(archive + tail, opens) for archive in (whole, noted) for tail, opens in tails.items()]
        cases += [(noted, True), (noted[:-1], False), (whole[:-1], False), (whole[:-2] + b"\1\0P" + b"K\5\6", False)]
        results = preview(*({"name": "a.zip", "data": data} for data, _ in cases))
        for (data, opens), result in zip(cases, results, strict=True):
            with self.subTest(data[-30:]):
                self.assertEqual(result.get("failed"), None if opens else "zip-unreadable")
                self.assertEqual(read(result) if opens else {}, {"a.txt": b"plain"} if opens else {})
        for data in (whole + end, whole + b"PK\5\6" + bytes(18)):
            self.assertEqual(preview({"name": "a.zip", "data": data})[0]["failed"], "zip-directory-damaged")

    def test_bombs_and_oversized_archives_are_refused(self):
        zeros = bytes(11 * 1024 * 1024)
        lying = bytearray(packed([("small.txt", zeros[:9_000_000])]))
        directory = lying.rindex(b"PK\x01\x02")
        lying[directory + 24:directory + 28] = struct.pack("<I", 10)
        refused = [
            ("archive-too-many-entries", "a.zip", packed([(str(at), b"") for at in range(2_049)])),
            ("archive-too-many-entries", "a.tar", tarred([(str(at), b"") for at in range(2_049)])),
            ("archive-path-too-long", "a.zip", packed([("x" * 1_025, b"")])),
            ("archive-path-too-long", "a.zip", renamed("x" * 1_025)),
            ("archive-expanded-too-large", "a.tar.gz", gzip.compress(tarred([("zeros", zeros)]))),
            ("archive-expanded-too-large", "a.gz", gzip.compress(zeros)),
            ("zip-unreadable", "a.zip", b"not an archive"),
        ]
        results = preview(*({"name": name, "data": data} for _, name, data in refused))
        self.assertEqual([result.get("failed") for result in results], [code for code, _, _ in refused])
        big, ratio, lied = preview({"name": "a.zip", "data": packed([("big", zeros)])},
                                   {"name": "a.zip", "data": packed([("ratio", zeros[:9_000_000])])},
                                   {"name": "a.zip", "data": bytes(lying)})
        self.assertEqual(read(big), {"big": "archive-entry-too-large"})
        self.assertEqual(read(ratio), {"ratio": "archive-expanded-too-large"})
        self.assertEqual(read(lied), {"small.txt": "archive-expanded-too-large"})

    def test_the_names_of_a_listing_have_a_total_size(self):
        for listed, said in (((100_000, 80), "100000"), ((2_049, 4_096), "archive-names-too-long")):
            done = subprocess.run(["node", "--input-type=module", "-e", PROGRAM, *map(str, SCRIPTS)], check=True, encoding="utf-8",
                                  capture_output=True, input=json.dumps({"listed": listed}))
            self.assertEqual(done.stdout.strip(), said)

    def test_a_long_text_arrives_only_as_its_start(self):
        sample = random.Random(3).randbytes(2_000_000)
        [result] = preview({"name": "a.gz", "data": gzip.compress(sample)})
        self.assertEqual(result["entries"][0]["size"], len(sample))
        self.assertEqual(read(result)["a"], sample[:1024 * 1024 + 1])

    def test_a_password_opens_an_entry_and_stays_for_the_next(self):
        reads = [[0, None], [0, "wrong"], [0, "secret"], [0, None]]
        for result in preview(*({"name": "a.zip", "data": data, "reads": reads} for data in (CRYPTO_ZIP, AES_ZIP))):
            first, wrong, right, again = result["contents"]
            self.assertEqual((first["failed"], wrong["failed"]), ("password-required", "password-incorrect"))
            self.assertEqual({base64.b64decode(told["content"]) for told in (right, again)}, {b"hidden text\n"})
            self.assertEqual({told["at"] for told in result["contents"]}, {0})

    def test_a_disk_image_reads_whole_and_in_parts(self):
        contents = {"Docs/long.txt": b"line\n" * 20_000, "Read & me.txt": b"read me\n", "again.txt": b"read me\n"}
        for ranged in (False, True):
            [result] = preview({"name": "a.dmg", "data": DISK_IMAGE, "ranged": ranged})
            files = read(result)
            self.assertEqual({name: files[name] for name in contents}, contents)
            self.assertEqual(result["volume"], "Small & Co")
            links = {entry["path"]: entry["link"] for entry in result["entries"] if entry.get("link")}
            self.assertEqual(links, {"link": "Docs/long.txt"})
            self.assertEqual(result["fetched"] > 0, ranged)
        [lost] = preview({"name": "a.dmg", "data": DISK_IMAGE, "ranged": "lost"})
        self.assertEqual(lost["failed"], "file-load-failed")

    def test_damage_ends_in_a_named_refusal_or_readable_content(self):
        chance = random.Random(2026)
        files = [("a.txt", b"plain"), ("dir/b.log", b"line\n" * 2_000)]
        cases = []
        for name, data in (("a.zip", packed(files)), ("a.tar", tarred(files)), ("a.tar.gz", gzip.compress(tarred(files))),
                           ("a.dmg", DISK_IMAGE)):
            for _ in range(150):
                damaged = bytearray(data[:chance.randrange(len(data))] if chance.random() < 0.2 else data)
                for _ in range(chance.randrange(1, 12)):
                    if damaged:
                        damaged[chance.randrange(len(damaged))] = chance.randrange(256)
                cases.append({"name": name, "data": bytes(damaged)})
        for case, result in zip(cases, preview(*cases), strict=True):
            for told in (result, *result["contents"]):
                if "failed" in told:
                    self.assertIn(told["failed"], REFUSALS, case["name"])
                elif told is result:
                    self.assertTrue(told["entries"], case["name"])
                else:
                    base64.b64decode(told["content"], validate=True)


if __name__ == "__main__":
    unittest.main()
