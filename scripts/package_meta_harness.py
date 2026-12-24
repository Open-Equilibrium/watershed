import argparse
import hashlib
import re
import shutil
import stat
import tarfile
import tomllib
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
META = ROOT / "meta-harness"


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
    archive = output / (bundle_name + (".zip" if windows else ".tar.gz"))
    output.mkdir()
    try:
        (stage / "bin").mkdir(parents=True)
        for file in [ROOT / "LICENSE", META / "LICENSE-t3code", ROOT / "THIRD_PARTY_NOTICES.md"]:
            Path(shutil.copyfile(file, stage / file.name)).chmod(0o644)
        for program, source_file in [("meta", args.meta), ("meta-launcher", args.launcher), ("liq", args.liq)]:
            binary = stage / "bin" / (program + (".exe" if windows else ""))
            shutil.copyfile(source_file, binary)
            binary.chmod(0o755)
        (stage / "bundle-info").write_bytes(f"{version}\n{platform}\n".encode())
        shutil.copytree(source, stage / "lib/meta-harness" / args.t3.name, symlinks=True)
        for file in stage.rglob("*"):
            mode = file.lstat().st_mode
            if not stat.S_ISREG(mode) and not stat.S_ISDIR(mode):
                raise ValueError(f"{file} is neither a file nor a folder, which meta install refuses")
        if windows:
            with zipfile.ZipFile(archive, "x", zipfile.ZIP_DEFLATED) as bundle:
                for file in sorted(stage.rglob("*")):
                    if file.is_file():
                        bundle.write(file, file.relative_to(output))
        else:
            shutil.copyfile(META / "install.sh", stage / "install.sh")
            (stage / "install.sh").chmod(0o755)
            with tarfile.open(archive, "x:gz") as bundle:
                bundle.add(stage, bundle_name)
        shutil.rmtree(stage)
        with archive.open("rb") as stream:
            digest = hashlib.file_digest(stream, "sha256").hexdigest()
        (output / "SHA256SUMS").write_bytes(f"{digest}  {archive.name}\n".encode())
        return archive
    except BaseException:
        shutil.rmtree(output)
        raise


if __name__ == "__main__":
    parser = argparse.ArgumentParser(prog="package-meta-harness", allow_abbrev=False)
    for option in ("--meta", "--launcher", "--liq", "--t3", "--output"):
        parser.add_argument(option, type=Path, required=True)
    parser.add_argument("--platform", choices=["darwin-arm64", "linux-x64", "win32-x64"], required=True)
    try:
        print(package(parser.parse_args()))
    except (OSError, ValueError) as error:
        parser.exit(1, f"package-meta-harness: {error}\n")
