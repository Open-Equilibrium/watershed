import argparse
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
from scripts.split_symbols import split

APP = ROOT / "liquid/app"
ID = "org.openequilibrium.liquid"
CONTROL = """Package: liquid
Version: {version}
Architecture: amd64
Maintainer: Watershed contributors <https://github.com/Open-Equilibrium/watershed>
Installed-Size: {size}
Depends: libc6 (>= {glibc}), libstdc++6, libgtk-3-0, libwebkit2gtk-4.1-0, libenchant-2-2, bubblewrap, libepoxy0, libfontconfig1, libegl1, libgles2, xdg-utils
Recommends: gnome-keyring | libpam-kwallet5, fonts-liberation
Section: utils
Priority: optional
Homepage: https://github.com/Open-Equilibrium/watershed
Description: Pages, Tables and Chat with agents
 Liquid keeps your Workspace on this computer, encrypted with a key in the
 system keyring.
"""


def glibc_of(bundle):
    needed = {(2, 17)}
    for path in bundle.rglob("*"):
        if path.is_file() and path.open("rb").read(4) == b"\x7fELF":
            symbols = subprocess.run(["objdump", "-T", path], capture_output=True, text=True, check=True).stdout
            for word in symbols.replace("(", " ").replace(")", " ").split():
                number = word.removeprefix("GLIBC_").split(".")
                if word.startswith("GLIBC_") and all(part.isdigit() for part in number):
                    needed.add(tuple(map(int, number)))
    return ".".join(map(str, max(needed)))


def package(bundle, version, output):
    subprocess.run([sys.executable, ROOT / "scripts/check_release_bundle.py", bundle], check=True)
    with tempfile.TemporaryDirectory() as folder:
        stage = Path(folder)
        stage.chmod(0o755)
        shutil.copytree(bundle, stage / "opt/liquid", symlinks=True)
        for path in sorted((stage / "opt/liquid").rglob("*")):
            if path.is_file() and not path.is_symlink():
                split(path, output.with_suffix(".symbols"))
        for icon in (APP / "linux/package/icons").glob("*.png"):
            place = stage / f"usr/share/icons/hicolor/{icon.stem}x{icon.stem}/apps"
            place.mkdir(parents=True)
            shutil.copy(icon, place / f"{ID}.png")
        desktop = stage / "usr/share/applications"
        desktop.mkdir(parents=True)
        shutil.copy(APP / "linux/package" / f"{ID}.desktop", desktop)
        notices = stage / "usr/share/doc/liquid"
        notices.mkdir(parents=True)
        shutil.copy(ROOT / "LICENSE", notices / "copyright")
        shutil.copy(ROOT / "THIRD_PARTY_NOTICES.md", notices)
        command = stage / "usr/bin/liquid"
        command.parent.mkdir()
        command.symlink_to("/opt/liquid/liquid")
        profile = stage / "usr/share/liquid/opt.liquid.liquid"
        profile.parent.mkdir(parents=True)
        shutil.copy(APP / "linux/package" / profile.name, profile)
        size = sum(path.lstat().st_size for path in stage.rglob("*")) // 1024
        control = stage / "DEBIAN/control"
        control.parent.mkdir()
        control.write_text(CONTROL.format(version=version, size=size, glibc=glibc_of(bundle)))
        for name in ("postinst", "prerm"):
            script = control.parent / name
            shutil.copy(APP / "linux/package" / name, script)
            script.chmod(0o755)
        subprocess.run(["chmod", "-R", "u=rwX,go=rX", stage], check=True)
        subprocess.run(["dpkg-deb", "--root-owner-group", "--build", stage, output], check=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("bundle", type=Path)
    parser.add_argument("version")
    parser.add_argument("output", type=Path)
    package(**vars(parser.parse_args()))
