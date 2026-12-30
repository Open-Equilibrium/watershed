import hashlib
import json
import subprocess
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
WHOLE = ("rust-toolchain.toml", ".cargo/config.toml")
TABLES = ("dependencies", "dev-dependencies", "build-dependencies")


def spec(need):
    return need if isinstance(need, dict) else {"version": need}


def foreign(manifest, shared):
    for table in TABLES:
        for name, need in manifest.get(table, {}).items():
            need = spec(need)
            if need.get("workspace"):
                base = spec(shared[name])
                need = base | {"features": [*base.get("features", []), *need.get("features", [])]}
            if "path" not in need:
                yield name, need | {"features": sorted(set(need.get("features", []))), "optional": False}
    for name, target in manifest.get("target", {}).items():
        for need in foreign(target, shared):
            yield name, *need
    for features in manifest.get("features", {}).values():
        yield from (feature for feature in features if "/" in feature)


def key(files):
    manifests = {path: tomllib.loads(text) for path, text in files.items() if path.endswith("Cargo.toml")}
    root = manifests["Cargo.toml"]
    shared = root["workspace"]["dependencies"]
    crates = {json.dumps(need, sort_keys=True) for manifest in manifests.values() for need in foreign(manifest, shared)}
    locked = [package for package in tomllib.loads(files["Cargo.lock"])["package"] if "source" in package]
    built_from = [*(files.get(path) for path in WHOLE), root.get("profile"), root.get("patch"), locked, sorted(crates)]
    return hashlib.sha256(json.dumps(built_from, sort_keys=True).encode()).hexdigest()


if __name__ == "__main__":
    names = subprocess.run(["git", "ls-files", "-z", "--", "Cargo.lock", "Cargo.toml", "**/Cargo.toml", *WHOLE],
                           cwd=ROOT, capture_output=True, text=True, check=True).stdout.split("\0")
    sys.stdout.write(key({name: (ROOT / name).read_text(encoding="utf-8") for name in names if name}))
