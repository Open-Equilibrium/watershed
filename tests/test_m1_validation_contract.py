import re
import stat
import subprocess
import tomllib
import unittest
from pathlib import Path
from git_fixture import git_environment

ROOT = Path.cwd().resolve()
PRIVATE = re.compile(
    r"(^|/)(\.git|\.ssh|\.gnupg|\.aws|\.azure|\.docker|\.kube|credentials|secrets|\.config/(gh|gcloud))(/|$)"
    r"|(^|/)(\.npmrc|\.pypirc|\.netrc|\.git-credentials|credentials\.toml|id_(rsa|dsa|ecdsa|ed25519)(_sk)?)$"
    r"|(^|/)\.env(\.|$)|\.(env|local|pem|key|p12|pfx)$|^(AGENTS\.md$|\.(agents|codex)/)", re.I)


def tracked(repo=ROOT, *patterns):
    root = repo.resolve()
    data = subprocess.check_output(["git", "ls-files", "-z", "--", *patterns], cwd=root, env=git_environment())
    for name in data.split(b"\0"):
        try:
            relative = name.decode()
            path = root / relative
            if not relative or PRIVATE.search(relative) or path.resolve() != path:
                continue
            info = path.lstat()
            if stat.S_ISREG(info.st_mode) and info.st_nlink == 1:
                yield path
        except (UnicodeDecodeError, FileNotFoundError):
            continue


def runtime_dependencies(manifest):
    for table in [manifest, manifest.get("workspace", {}), *manifest.get("target", {}).values()]:
        for kind in ("dependencies", "dev-dependencies", "build-dependencies"):
            for name, spec in table.get(kind, {}).items():
                package = spec.get("package", name) if isinstance(spec, dict) else name
                if re.fullmatch(r"(node|nodejs|node-api|napi|neon)([-_].*)?", package):
                    yield package


class Repository(unittest.TestCase):
    def test_only_live_decisions_are_referenced(self):
        docs = set(tracked(ROOT, "*.md", "*.html"))
        index = ROOT / "docs/decisions/open-decisions.html"
        self.assertIn(index, docs)
        live = set(re.findall(r'<[a-z][^>]*\bid="d-([0-9]{3})"', index.read_text()))
        for path in docs:
            self.assertFalse(set(re.findall(r"\bD-([0-9]{3})\b", path.read_text())) - live, path)

    def test_pins_and_runtime(self):
        fixture = tomllib.loads('[target.unix.build-dependencies]\nx={package="node-api"}\n[package.metadata.dependencies]\nneon="1"')
        self.assertEqual(list(runtime_dependencies(fixture)), ["node-api"])
        manifests = set(tracked(ROOT, "Cargo.toml", "*/Cargo.toml", ":(exclude)**/target/**"))
        self.assertIn(ROOT / "Cargo.toml", manifests)
        for path in manifests:
            manifest = tomllib.loads(path.read_text())
            self.assertEqual(list(runtime_dependencies(manifest)), [], path)
            for name, spec in manifest.get("workspace", {}).get("dependencies", {}).items():
                spec = spec if isinstance(spec, dict) else {"version": spec}
                if "path" not in spec:
                    self.assertRegex(spec.get("version", ""), r"^=\d+\.\d+\.\d+(-[0-9A-Za-z-]+(\.[0-9A-Za-z-]+)*)?$", name)
