import argparse
import hashlib
import json
import re
import shutil
import stat
import sys
import tarfile
import time
import tomllib
import zipfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from scripts.split_symbols import split

ROOT = Path(__file__).resolve().parents[1]
META = ROOT / "meta-harness"
NOT_ON_WINDOWS = re.compile(
    r"""[^ -~]|[\\:*?"<>|]|[. ]$|^(con|prn|aux|nul|com\d|lpt\d|conin\$|conout\$) *(\.|$)""", re.I)
MOST_ENTRIES = 20_000
LARGEST_ARCHIVE = 1024 ** 3
LARGEST_UNPACKED = 2 * LARGEST_ARCHIVE
TEST_ENTRY = b"META_HARNESS_TEST_RELEASES"
LIMITS = ["MOST_ENTRIES", "LARGEST_ARCHIVE", "LARGEST_UNPACKED"]


def check_limits(entries, size, unpacked):
    for what, found, most in [("entries", entries, MOST_ENTRIES), ("bytes", size, LARGEST_ARCHIVE),
                              ("unpacked bytes", unpacked, LARGEST_UNPACKED)]:
        if found > most:
            raise ValueError(f"the archive has {found} {what}, more than an update unpacks ({most})")


def check_names(names):
    seen = {}
    for name in sorted(names):
        if NOT_ON_WINDOWS.search(name.rsplit("/", 1)[-1]):
            raise ValueError(f"{name} has a name that an update refuses")
        if (other := seen.setdefault(name.lower(), name)) != name:
            raise ValueError(f"{name} and {other} differ only in case, which an update refuses")


def write_tar(archive, stage):
    now = int(time.time())

    def plain(info):
        info.uid = info.gid = 0
        info.uname = info.gname = ""
        info.mtime = now
        info.mode &= 0o777
        try:
            info.tobuf(tarfile.USTAR_FORMAT, "ascii", "strict")
        except ValueError as error:
            raise ValueError(f"{info.name} does not fit into the archive ({error}): at most 100 bytes, "
                             "after at most 155 bytes of folders") from error
        return info

    with tarfile.open(archive, "x:gz", format=tarfile.USTAR_FORMAT) as bundle:
        bundle.add(stage, stage.name, filter=plain)


def package(args):
    platform = args.platform
    windows = platform == "win32-x64"
    version = tomllib.loads((ROOT / "Cargo.toml").read_text())["workspace"]["package"]["version"]
    if not re.fullmatch(r"\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?(\+[0-9A-Za-z.-]+)?", version):
        raise ValueError("invalid workspace version")
    pin = re.search(r"^version\s+(\S+)\s*$", (META / "t3.lock").read_text(), re.M)
    if not pin or args.t3.name != f"t3-{pin[1]}-{platform}":
        raise ValueError("the T3 Code folder must match t3.lock and the selected platform")
    source = args.t3.resolve(strict=True)
    if not (source / ("t3.exe" if windows else "t3")).is_file():
        raise ValueError("missing T3 Code program")
    output = args.output.absolute()
    bundle_name = f"meta-harness-{version}-{platform}"
    stage = output / bundle_name
    archives = [output / (bundle_name + ".tar.gz")]
    output.mkdir()
    try:
        (stage / "bin").mkdir(parents=True)
        for file in [ROOT / "LICENSE", META / "LICENSE-t3code", ROOT / "THIRD_PARTY_NOTICES.md"]:
            Path(shutil.copyfile(file, stage / file.name)).chmod(0o644)
        for program, source_file in [("meta", args.meta), ("meta-launcher", args.launcher), ("liq", args.liq)]:
            binary = stage / "bin" / (program + (".exe" if windows else ""))
            shutil.copyfile(source_file, binary)
            if TEST_ENTRY in binary.read_bytes():
                raise ValueError(f"{source_file} was built for tests: it trusts keys and releases from its environment")
            binary.chmod(0o755)
            split(binary, output / "symbols", source_file)
        (stage / "bundle-info").write_bytes(f"{version}\n{platform}\n".encode())
        shutil.copytree(source, stage / "lib/meta-harness" / args.t3.name, symlinks=True)
        files = list(stage.rglob("*"))
        for file in files:
            mode = file.lstat().st_mode
            if not stat.S_ISREG(mode) and not stat.S_ISDIR(mode):
                raise ValueError(f"{file} is neither a file nor a folder, which meta install refuses")
        check_names(file.relative_to(stage).as_posix() for file in files)
        if windows:
            archives.append(output / (bundle_name + ".zip"))
            with zipfile.ZipFile(archives[1], "x", zipfile.ZIP_DEFLATED) as bundle:
                for file in sorted(stage.rglob("*")):
                    if file.is_file():
                        bundle.write(file, file.relative_to(output))
        else:
            shutil.copyfile(META / "install.sh", stage / "install.sh")
            (stage / "install.sh").chmod(0o755)
        write_tar(archives[0], stage)
        files = [stage, *stage.rglob("*")]
        unpacked = sum(file.stat().st_size for file in files if file.is_file())
        check_limits(len(files), archives[0].stat().st_size, unpacked)
        shutil.rmtree(stage)
        sums = {}
        for archive in archives:
            with archive.open("rb") as stream:
                sums[archive.name] = hashlib.file_digest(stream, "sha256").hexdigest()
        (output / "SHA256SUMS").write_bytes("".join(f"{sums[name]}  {name}\n" for name in sorted(sums)).encode())
        update = archives[0]
        (output / "release-file.json").write_text(json.dumps({platform: {
            "name": update.name, "size": update.stat().st_size, "unpacked": unpacked, "sha256": sums[update.name]}}))
        return archives
    except BaseException:
        shutil.rmtree(output)
        raise


if __name__ == "__main__":
    parser = argparse.ArgumentParser(prog="package-meta-harness", allow_abbrev=False)
    for option in ("--meta", "--launcher", "--liq", "--t3", "--output"):
        parser.add_argument(option, type=Path, required=True)
    parser.add_argument("--platform", choices=["darwin-arm64", "linux-x64", "win32-x64"], required=True)
    try:
        print(*package(parser.parse_args()), sep="\n")
    except (OSError, ValueError) as error:
        parser.exit(1, f"package-meta-harness: {error}\n")
