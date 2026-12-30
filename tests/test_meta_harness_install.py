import hashlib
import os
import platform
import re
import subprocess
import shutil
import tarfile
import tempfile
import tomllib
import unittest
from pathlib import Path

from scripts import package_meta_harness as packaging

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
        archives = [self.out / (name + suffix) for suffix in ([".tar.gz", ".zip"] if windows else [".tar.gz"])]
        digests = [f"{hashlib.sha256(archive.read_bytes()).hexdigest()}  {archive.name}\n" for archive in archives]
        self.assertEqual((self.out / "SHA256SUMS").read_text(), "".join(digests))
        with tarfile.open(archives[0]) as update:
            self.assertEqual({(file.uid, file.gid, file.uname, file.gname) for file in update}, {(0, 0, "", "")})
        bundle = self.root / name
        lib = f"lib/meta-harness/{folder.name}"
        expected = {p.name: p.read_bytes() for p in NOTICES}
        expected.update({"bin/meta" + suffix: self.meta.read_bytes(), "bin/meta-launcher" + suffix: b"launcher",
                         "bin/liq" + suffix: b"liq",
                         f"{lib}/client/index.html": b"client", f"{lib}/{program.name}": b"program",
                         "bundle-info": f"{VERSION}\n{target}\n".encode()})
        if windows:
            shutil.unpack_archive(archives[0], self.root / "update", filter="data")
            self.assertEqual({p: data and data[0] for p, data in snapshot(self.root / "update" / name).items()},
                             self.unzipped(archives[1], name))
        shutil.unpack_archive(archives[-1], self.root, **({} if windows else {"filter": "data"}))
        if not windows:
            expected["install.sh"] = Path("meta-harness/install.sh").read_bytes()
            for path in ["install.sh", "bin/liq", "bin/meta", "bin/meta-launcher", lib + "/t3"]:
                self.assertTrue(os.access(bundle / path, os.X_OK))
        self.assertEqual({p.as_posix(): data[0] for p, data in snapshot(bundle).items() if data}, expected)
        return bundle

    def unzipped(self, archive, name):
        shutil.unpack_archive(archive, self.root / "by-hand")
        return {p: data and data[0] for p, data in snapshot(self.root / "by-hand" / name).items()}

    def test_a_program_built_for_tests_is_never_packaged(self):
        folder = self.root / f"t3-{T3}-linux-x64"
        folder.mkdir()
        (folder / "t3").write_bytes(b"program")
        for program in [self.meta, self.launcher, self.liq]:
            built = program.read_bytes()
            program.write_bytes(built + b"\0META_HARNESS_TEST_RELEASES\0")
            refused = self.package("linux-x64", folder)
            self.assertNotEqual(refused.returncode, 0)
            self.assertIn(f"{program} was built for tests", refused.stderr)
            self.assertFalse(self.out.exists())
            program.write_bytes(built)

    @unittest.skipUnless(shutil.which("cc") and os.name != "nt", "needs a C compiler")
    def test_the_names_of_functions_lie_beside_the_archive_and_not_in_it(self):
        source = "static int crash_here(int n) { return n - 1; }\nint main(int n, char **all) { return crash_here(n); }\n"
        subprocess.run(["cc", "-O0", "-x", "c", "-", "-o", self.meta], input=source, text=True, check=True)
        folder = self.root / f"t3-{T3}-linux-x64"
        folder.mkdir()
        (folder / "t3").write_bytes(b"program")
        result = self.package("linux-x64", folder)
        self.assertEqual(result.returncode, 0, result.stderr)
        with tarfile.open(next(self.out.glob("*.tar.gz"))) as update:
            update.extractall(self.root / "shipped", filter="data")
        shipped = next(self.root.glob("shipped/*/bin/meta"))
        self.assertEqual(subprocess.run([shipped]).returncode, 0)
        self.assertFalse(b"crash_here" in shipped.read_bytes())
        self.assertTrue(any(b"crash_here" in file.read_bytes() for file in (self.out / "symbols").rglob("*") if file.is_file()))

    def test_a_file_that_an_update_would_refuse_stops_the_packaging(self):
        folder = self.root / f"t3-{T3}-linux-x64"
        folder.mkdir()
        (folder / "t3").write_bytes(b"program")
        for path, why in [("a" * 101, "does not fit"), ("/".join(["f" * 50, "g" * 50, "h" * 60]), "does not fit"),
                          ("ä", "refuses")]:
            file = folder / path
            file.parent.mkdir(parents=True, exist_ok=True)
            file.write_bytes(b"")
            refused = self.package("linux-x64", folder)
            self.assertNotEqual(refused.returncode, 0)
            self.assertIn(why, refused.stderr)
            self.assertIn(path, refused.stderr)
            self.assertFalse(self.out.exists())
            file.unlink()
        shutil.rmtree(folder / ("f" * 50))
        result = self.package("linux-x64", folder)
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_names_that_an_update_would_refuse_are_refused(self):
        packaging.check_names(["bin", "bin/meta", "lib/$_a+b@c 1.js", "lib/console"])
        for name in ["a:b", "a\\b", "what?", "aux.js", "com1", "con .txt", "CONIN$", "end.", "end ", "a\tb", "ä"]:
            with self.assertRaisesRegex(ValueError, "refuses"):
                packaging.check_names(["bin", f"bin/{name}"])
        with self.assertRaisesRegex(ValueError, "bin/meta and bin/Meta differ only in case"):
            packaging.check_names(["bin", "bin/meta", "bin/Meta"])

    def test_the_packaging_refuses_what_is_larger_than_an_update_unpacks(self):
        source = Path("meta-harness/meta-harness-core/src/release.rs").read_text()
        reader = {}
        for name, value in re.findall(r"^const ((?:MOST|LARGEST)_\w+): \w+ = ([\w* ]+);$", source, re.M):
            reader[name] = eval(value, {}, reader)
        self.assertEqual(reader, {name: getattr(packaging, name) for name in packaging.LIMITS})
        most = [reader[name] for name in packaging.LIMITS]
        packaging.check_limits(*most)
        for at in range(len(most)):
            with self.assertRaisesRegex(ValueError, "more than an update unpacks"):
                packaging.check_limits(*(limit + (at == index) for index, limit in enumerate(most)))

    @unittest.skipIf(os.name == "nt", "Windows has no such rights")
    def test_special_rights_of_the_build_folder_stay_out_of_the_archive(self):
        folder = self.root / f"t3-{T3}-linux-x64"
        (folder / "client").mkdir(parents=True)
        (folder / "t3").write_bytes(b"program")
        for path, mode in [(folder / "client", 0o3755), (folder / "t3", 0o4755)]:
            path.chmod(mode)
            self.assertEqual(path.stat().st_mode & 0o7777, mode)
        result = self.package("linux-x64", folder)
        self.assertEqual(result.returncode, 0, result.stderr)
        with tarfile.open(next(self.out.glob("*.tar.gz"))) as update:
            self.assertEqual([file.name for file in update if file.mode & 0o7000], [])

    def test_bad_download_never_reaches_extraction(self):
        script = """globalThis.fetch = async url => {
                const platform = process.platform + '-' + process.arch;
                const ext = process.platform === 'win32' ? 'zip' : 'tar.gz';
                if (!url.endsWith('/vVERSION/t3-VERSION-' + platform + '.' + ext)) throw new Error('wrong pin');
                return new Response('corrupt');
            };
            await import('./scripts/install-t3.mjs');""".replace("VERSION", T3)
        result = subprocess.run(["node", "--input-type=module", "-e", script, "--", "install", self.out],
                                text=True, capture_output=True)
        self.assertTrue(result.returncode and "SHA-256" in result.stderr, result.stderr)
        self.assertEqual(snapshot(self.out), {})

    @unittest.skipUnless(HOST, "supported installer host")
    def test_t3_is_unpacked_under_its_pin_whatever_folder_the_archive_names(self):
        repository = self.root / "repository"
        for script in ["install-t3.mjs", "locked-download.mjs"]:
            (repository / "scripts").mkdir(parents=True, exist_ok=True)
            shutil.copy(Path("scripts") / script, repository / "scripts")
        (repository / "meta-harness").mkdir()
        script = f"""globalThis.fetch = async () => new Response(readFileSync({str(self.root / "archive")!r}));
            import {{ readFileSync }} from 'node:fs';
            await import({str(repository / "scripts/install-t3.mjs")!r});"""
        name = f"t3-{T3}-{HOST}"
        for top, program in [(name, "t3"), (f"t3-{HOST}", "t3"), (name, "moved")]:
            content = self.root / f"{top}-{program}" / top
            (content / "lib").mkdir(parents=True)
            (content / "lib/library").write_bytes(b"library")
            shutil.copy(self.meta, content / program)
            with tarfile.open(self.root / "archive", "w:gz") as archive:
                archive.add(content, top)
            digest = hashlib.sha256((self.root / "archive").read_bytes()).hexdigest()
            (repository / "meta-harness/t3.lock").write_text(f"version {T3}\n{HOST} {digest}\n")
            folder = content.parent / "installed"
            result = subprocess.run(["node", "--input-type=module", "-e", script, "--", "install", folder],
                                    text=True, capture_output=True)
            if program == "t3":
                self.assertEqual((result.returncode, result.stdout), (0, str(folder / name / "t3")), result.stderr)
                self.assertTrue(os.access(result.stdout, os.X_OK))
                self.assertEqual((folder / name / "lib/library").read_bytes(), b"library")
            else:
                self.assertEqual((result.returncode, result.stdout), (1, ""))
                self.assertIn(f"{name} has no ", result.stderr)

    def test_installer_rejects_pin_selection_before_download(self):
        script = """globalThis.fetch = () => { throw new Error('unexpected download'); };
            await import('./scripts/install-t3.mjs');"""
        result = subprocess.run(["node", "--input-type=module", "-e", script, "--", "install", self.out,
                                 "--previous-test-pin"], text=True, capture_output=True)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("usage: install-t3.mjs <folder>", result.stderr)
        self.assertFalse(self.out.exists())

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
