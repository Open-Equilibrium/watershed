import hashlib
import os
import platform
import re
import subprocess
import shutil
import tempfile
import tomllib
import unittest
from pathlib import Path

VERSION = tomllib.loads(Path("Cargo.toml").read_text())["workspace"]["package"]["version"]
T3 = re.search(r"^version (\S+)$", Path("meta-harness/t3.lock").read_text(), re.M)[1]
HOST = {("Darwin", "arm64"): "darwin-arm64", ("Linux", "x86_64"): "linux-x64"}.get((platform.system(), platform.machine()))
NOTICES = [Path("LICENSE"), Path("meta-harness/LICENSE-t3code"), Path("THIRD_PARTY_NOTICES.md")]


def snapshot(root):
    return {p.relative_to(root): (p.read_bytes(), p.stat().st_mode) if p.is_file() else None for p in root.rglob("*")}


class Distribution(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.meta = self.root / "meta"
        self.meta.write_text('#!/bin/sh\nprintf "%s\\n" "$0" "$@"\nexit ${STATUS:-0}\n')
        self.meta.chmod(0o755)
        self.launcher = self.root / "launcher"
        self.launcher.write_bytes(b"launcher")
        self.liq = self.root / "liq"
        self.liq.write_bytes(b"liq")
        self.out = self.root / "download"

    def package(self, target, folder):
        return subprocess.run(["node", "scripts/package-meta-harness.mjs", "--meta", self.meta, "--launcher", self.launcher,
                               "--liq", self.liq, "--t3", folder, "--platform", target, "--output", self.out], text=True, capture_output=True, timeout=60)

    def unpack(self, target):
        windows = target == "win32-x64"
        suffix = ".exe" if windows else ""
        name = f"meta-harness-{VERSION}-{target}"
        folder = self.root / f"t3-{T3}-{target}"
        source = self.root / target
        source.mkdir()
        folder.symlink_to(source, target_is_directory=True)
        program = source / ("t3" + suffix)
        program.write_bytes(b"program")
        program.chmod(0o755)
        (source / "helper").symlink_to(program.name)
        refused = self.package(target, folder)
        self.assertNotEqual(refused.returncode, 0)
        self.assertIn("neither a file nor a folder", refused.stderr)
        self.assertFalse(self.out.exists())
        (source / "helper").unlink()
        (source / "client").mkdir()
        (source / "client/index.html").write_bytes(b"client")
        result = self.package(target, folder)
        self.assertEqual(result.returncode, 0, result.stderr)
        archive = self.out / (name + (".zip" if windows else ".tar.gz"))
        digest = hashlib.sha256(archive.read_bytes()).hexdigest()
        self.assertEqual((self.out / "SHA256SUMS").read_text(), f"{digest}  {archive.name}\n")
        bundle = self.root / name
        lib = f"lib/meta-harness/{folder.name}"
        expected = {p.name: p.read_bytes() for p in NOTICES}
        expected.update({"bin/meta" + suffix: self.meta.read_bytes(), "bin/meta-launcher" + suffix: b"launcher",
                         "bin/liq" + suffix: b"liq",
                         f"{lib}/client/index.html": b"client", f"{lib}/{program.name}": b"program",
                         "bundle-info": f"{VERSION}\n{target}\n".encode()})
        shutil.unpack_archive(archive, self.root, **({} if windows else {"filter": "data"}))
        if not windows:
            expected["install.sh"] = Path("meta-harness/install.sh").read_bytes()
            for path in ["install.sh", "bin/liq", "bin/meta", "bin/meta-launcher", lib + "/t3"]:
                self.assertTrue(os.access(bundle / path, os.X_OK))
        self.assertEqual({p.as_posix(): data[0] for p, data in snapshot(bundle).items() if data}, expected)
        return bundle

    def test_bad_download_never_reaches_extraction(self):
        script = """globalThis.fetch = async () => new Response('corrupt');
            await import('./scripts/install-t3.mjs');"""
        result = subprocess.run(["node", "--input-type=module", "-e", script, "--", "install", self.out],
                                text=True, capture_output=True)
        self.assertTrue(result.returncode and "SHA-256" in result.stderr, result.stderr)
        self.assertEqual(snapshot(self.out), {})

    def test_archives_and_refusals(self):
        for target in ["linux-x64", "darwin-arm64", "win32-x64"]:
            self.out = self.root / ("out-" + target)
            self.unpack(target)
            before = snapshot(self.out)
            self.assertNotEqual(self.package(target, self.root / f"t3-{T3}-{target}").returncode, 0)
            self.assertEqual(snapshot(self.out), before)
        self.out = self.root / "invalid"
        wrong = self.root / "t3-0.0.1-linux-x64"
        wrong.symlink_to(self.root / "linux-x64")
        self.assertNotEqual(self.package("linux-x64", wrong).returncode, 0)
        self.assertFalse(self.out.exists())

    @unittest.skipUnless(HOST, "supported installer host")
    def test_install_script_hands_over_to_the_download_for_this_host(self):
        bundle = self.unpack(HOST)
        arguments = ["--prefix", "/a b", "", "*"]
        def install(status):
            return subprocess.run(["sh", "install.sh", *arguments], cwd=bundle, timeout=60, capture_output=True,
                                  text=True, env=dict(PATH=os.environ["PATH"], STATUS=status))
        for status in [0, 7]:
            ran = install(str(status))
            handed = [f"{bundle.resolve()}/bin/meta", "install", *arguments]
            self.assertEqual((ran.returncode, ran.stdout.split("\n")[:-1]), (status, handed))
        for info in [f"{VERSION}\nwin32-x64\n", ""]:
            (bundle / "bundle-info").write_text(info)
            refused = install("0")
            self.assertEqual((refused.returncode, refused.stdout), (1, ""))
            self.assertIn("download is for", refused.stderr)
