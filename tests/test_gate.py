import json
import re
import subprocess
import tomllib
import unittest
from os.path import dirname, join, normpath
from pathlib import Path


class Gate(unittest.TestCase):
    def test_a_file_that_rust_reads_outside_its_package_selects_the_package(self):
        tracked = subprocess.run(["git", "ls-files"], capture_output=True, text=True, check=True).stdout.splitlines()
        reads = set()
        for manifest in (path for path in tracked if path.endswith("/Cargo.toml")):
            crate, name = dirname(manifest), tomllib.loads(Path(manifest).read_text())["package"]["name"]
            for source in (path for path in tracked if path.startswith(crate + "/") and path.endswith(".rs")):
                for text in re.findall(r'"/?([\w.-]+/[\w./-]+)"', Path(source).read_text()):
                    for path in (normpath(join(start, text)) for start in (dirname(source), crate, "")):
                        if path + "/" in crate + "/" or path.startswith(crate + "/"):
                            continue
                        reads |= {(name, path if path in tracked else path + "/any") for file in tracked if file == path or file.startswith(path + "/")}
        self.assertIn(("liquid_bridge", "tests/fixtures/small.sqlite"), reads)
        self.assertIn(("meta-harness-core", "scripts/package-meta-harness.mjs"), reads)
        subprocess.run(["node", "--input-type=module", "-e", """
            import {deepEqual} from 'node:assert/strict';
            import { select } from './scripts/gate.mjs';
            deepEqual(JSON.parse(process.argv[1]).filter(([name, path]) => !select([path]).rust.includes(name)), []);
        """, json.dumps(sorted(reads))], check=True)
