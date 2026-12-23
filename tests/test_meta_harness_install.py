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
        self.meta.write_text('#!/bin/sh\necho "$0 $*" >> "$HOME/log"\nexit ${STATUS:-0}\n')
        self.meta.chmod(0o755)
        self.liq = self.root / "liq"
        self.liq.write_bytes(b"liq")
        self.out = self.root / "download"

    def package(self, target, folder):
        return subprocess.run(["node", "scripts/package-meta-harness.mjs", "--meta", self.meta, "--liq", self.liq, "--t3", folder,
                               "--platform", target, "--output", self.out], text=True, capture_output=True, timeout=60)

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
        if windows:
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
        expected.update({"bin/meta" + suffix: self.meta.read_bytes(), "bin/liq" + suffix: b"liq", f"{lib}/{program.name}": b"program",
                         "bundle-info": f"{VERSION}\n{target}\n".encode()})
        shutil.unpack_archive(archive, self.root, **({} if windows else {"filter": "data"}))
        if windows:
            expected[lib + "/client/index.html"] = b"client"
        else:
            expected.update({"install.sh": Path("meta-harness/install.sh").read_bytes(), lib + "/helper": b"program"})
            self.assertEqual(os.readlink(bundle / lib / "helper"), "t3")
            for path in ["install.sh", "bin/liq", "bin/meta", lib + "/t3"]:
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
    def test_install_upgrade_and_failure_boundaries(self):
        bundle = self.unpack(HOST)
        prefix = self.root / ".local/meta-harness"
        log = self.root / "log"
        stand_in = self.root / "stand-in"
        stand_in.mkdir()
        (stand_in / "mv").write_text('#!/bin/sh\ncase "$*" in *.meta.install.*) exit 1 ;; esac\nexec /bin/mv "$@"\n')
        (stand_in / "mv").chmod(0o755)
        def install(*args, status="0", stuck=False):
            path = f"{stand_in}:" * stuck + os.environ["PATH"]
            return subprocess.run(["sh", "install.sh", *args], cwd=bundle, timeout=60, capture_output=True,
                                  text=True, env=dict(HOME=str(self.root), PATH=path, STATUS=status))
        for path in ["relative", str(prefix) + "\nx", self.root / ".meta-harness", prefix]:
            if path == prefix:
                (bundle / "bundle-info").write_text(f"{VERSION}\nwin32-x64\n")
            before = snapshot(self.root)
            self.assertNotEqual(install("--prefix", path).returncode, 0)
            self.assertEqual(snapshot(self.root), before)
        (bundle / "bundle-info").write_text(f"{VERSION}\n{HOST}\n")
        self.assertNotEqual(install(stuck=True).returncode, 0)
        self.assertEqual({p.name for p, data in snapshot(prefix).items() if data}, {p.name for p in NOTICES})
        first = install()
        self.assertEqual(first.returncode, 0, first.stderr)
        self.assertIn(f'export PATH="{prefix}/bin:$PATH"', first.stdout)
        self.assertEqual((prefix / "bin/liq").read_bytes(), b"liq")
        self.assertEqual((prefix / "bin/liq").stat().st_mode & 0o777, 0o755)
        for notice in NOTICES:
            self.assertEqual((prefix / "share/meta-harness" / notice.name).read_bytes(), notice.read_bytes())
        lib = prefix / "lib/meta-harness"
        shutil.copytree(lib / f"t3-{T3}-{HOST}", lib / f"t3-0.0.1-{HOST}", symlinks=True)
        (lib / f"t3-{T3}-{HOST}/t3").write_bytes(b"old program")
        for own in ["t3-notes", ".notes.old"]:
            (lib / own).mkdir()
        (bundle / "bin/meta").write_bytes(self.meta.read_bytes() + b"\n")
        (bundle / "bin/liq").write_bytes(b"new liq")
        if os.geteuid() != 0:
            (prefix / "bin").chmod(0o555)
            self.addCleanup((prefix / "bin").chmod, 0o755)
            before = snapshot(prefix)
            self.assertNotEqual(install().returncode, 0)
            self.assertEqual(snapshot(prefix), before)
            (prefix / "bin").chmod(0o755)
        before = snapshot(prefix)
        self.assertNotEqual(install(stuck=True).returncode, 0)
        self.assertEqual(snapshot(prefix), before)
        self.assertEqual(install("--prefix", prefix).returncode, 0)
        self.assertEqual(log.read_text().splitlines(), [f"{prefix}/bin/meta service install"] * 2)
        self.assertEqual(sorted(p.name for p in lib.iterdir()), [".notes.old", "liq", f"t3-{T3}-{HOST}", "t3-notes"])
        self.assertEqual(next(lib.glob("*/t3")).read_bytes(), b"program")
        self.assertEqual(os.readlink(next(lib.glob("*/helper"))), "t3")
        self.assertTrue(os.access(next(lib.glob("*/t3")), os.X_OK))
        self.assertEqual((prefix / "bin/liq").read_bytes(), b"new liq")
        self.assertEqual((prefix / "bin/liq").stat().st_mode & 0o777, 0o755)
        self.assertEqual(sorted(p.name for p in (prefix / "bin").iterdir()), ["liq", "meta"])
        same = self.root / "same"
        shutil.copy(prefix / "bin/liq", same)
        liq, meta, copy = prefix / "bin/liq", prefix / "bin/meta", lib / "liq"
        for replace in [lambda: liq.write_bytes(b"other liq"), lambda: (liq.unlink(), liq.symlink_to(same)),
                        lambda: (liq.unlink(), shutil.copy(same, liq), copy.unlink()),
                        lambda: (shutil.copy(same, copy), meta.unlink(), meta.mkdir())]:
            replace()
            before = snapshot(prefix)
            refused = install()
            self.assertNotEqual(refused.returncode, 0)
            self.assertIn("did not install", refused.stderr)
            self.assertEqual(snapshot(prefix), before)
        meta.rmdir()
        liq.unlink()
        failed = install(status="1")
        self.assertNotEqual(failed.returncode, 0)
        self.assertIn("--no-service", failed.stderr)
        self.assertEqual((prefix / "bin/meta").read_bytes(), (bundle / "bin/meta").read_bytes())
        log.unlink()
        self.assertEqual(install("--no-service").returncode, 0)
        self.assertFalse(log.exists())

    @unittest.skipUnless(HOST, "supported installer host")
    def test_an_install_killed_after_any_move_is_finished_by_the_next(self):
        bundle = self.unpack(HOST)
        moves = self.root / "moves"
        killer = self.root / "killer"
        killer.mkdir()
        (killer / "mv").write_text('#!/bin/sh\n/bin/mv "$@" || exit\necho >> "$HOME/moves"\n'
                                   '[ "$(($(wc -l < "$HOME/moves")))" -ne "$KILL" ] || kill -9 "$PPID"\n')
        (killer / "mv").chmod(0o755)
        def install(prefix, version, kill=0):
            (bundle / "bin/liq").write_bytes(version)
            moves.unlink(missing_ok=True)
            path = f"{killer}:{os.environ['PATH']}"
            return subprocess.run(["sh", "install.sh", "--no-service", "--prefix", prefix], cwd=bundle, timeout=60, text=True,
                                  capture_output=True, env=dict(HOME=str(self.root), PATH=path, KILL=str(kill)))
        for before in [None, b"first"]:
            for kill in range(1, 100):
                prefix = self.root / f"{before}-{kill}"
                if before:
                    self.assertEqual(install(prefix, before).returncode, 0)
                if install(prefix, b"second", kill).returncode == 0:
                    break
                liq = prefix / "bin/liq"
                left = liq.read_bytes() if liq.exists() else None
                liq.write_bytes(b"someone's liq")
                found = snapshot(prefix)
                refused = install(prefix, b"third")
                self.assertIn("did not install", refused.stderr)
                self.assertEqual(snapshot(prefix), found)
                liq.unlink()
                if left:
                    liq.write_bytes(left)
                    self.assertEqual(install(prefix, b"third", 1).returncode, -9)
                finished = install(prefix, b"third")
                self.assertEqual(finished.returncode, 0, f"{before} {kill}: {finished.stderr}")
                lib = prefix / "lib/meta-harness"
                self.assertEqual([liq.read_bytes(), (lib / "liq").read_bytes()], [b"third"] * 2)
                self.assertEqual([p.name for p in lib.glob("liq*")], ["liq"])
            self.assertGreater(kill, 4)
