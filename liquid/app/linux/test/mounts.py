import sys
from pathlib import Path


def children(parent):
    for task in parent.glob("task/*/children"):
        for pid in task.read_text().split():
            child = Path("/proc") / pid
            if child.is_dir():
                yield child
                yield from children(child)


home, cache = map(Path, sys.argv[2:])
found = False
for child in children(Path("/proc") / sys.argv[1]):
    if not (child / "comm").read_text().startswith("WebKitWebProces"):
        continue
    found = True
    mounts = (child / "mountinfo").read_text().splitlines()
    paths = [line.split()[4] for line in mounts]
    print("Cache mounts", [path for path in paths if path.startswith(str(cache))])
    assert str(cache) not in paths
    assert str(cache / "fontconfig") in paths
    assert cache.parent == home and cache.name.startswith("liquid-web-")
    media = cache / "gstreamer"
    assert media.stat().st_mode & 0o777 == 0o700
    assert str(media) in paths
    assert str(home / ".cache") not in paths
    assert not (child / "root" / home.relative_to("/") / ".cache/other").exists()
assert found
