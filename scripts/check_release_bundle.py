import mmap
import sys
from pathlib import Path

BRIDGE = b"frb_get_rust_content_hash"
TEST_ENTRY = (b"liquid_test_", b"liquid-bridge/src/harness")


def found(path, needles):
    with path.open("rb") as file:
        if not path.stat().st_size:
            return []
        with mmap.mmap(file.fileno(), 0, access=mmap.ACCESS_READ) as content:
            return [needle for needle in needles if content.find(needle) >= 0]


def problems(bundle):
    files = [path for path in sorted(bundle.rglob("*")) if path.is_file() and not path.is_symlink()]
    if not any(found(path, [BRIDGE]) for path in files):
        return [f"{bundle} holds no Liquid bridge library"]
    return [f"{path} holds the test entry: {needle.decode()}"
            for path in files for needle in found(path, TEST_ENTRY)]


if __name__ == "__main__":
    if len(sys.argv) < 2:
        sys.exit("name the built bundles to check")
    if wrong := [problem for name in sys.argv[1:] for problem in problems(Path(name))]:
        sys.exit("\n".join(wrong))
    print("The Liquid bridge is in the bundle without its test entry.")
