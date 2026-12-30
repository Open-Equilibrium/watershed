import json
import re
import subprocess
import tomllib
import unittest
from os.path import dirname, join, normpath
from pathlib import Path


class Gate(unittest.TestCase):
    def test_selected_suites(self):
        subprocess.run(["node", "--input-type=module", "-e", """
            import {deepEqual, ok} from 'node:assert/strict';
            import { select } from './scripts/gate.mjs';
            const plan = (...paths) => select(paths);
            const none = {rust: [], flutter: [], python: false};
            deepEqual(plan('AGENTS.md', '.agents/a.py', '.codex/config.toml'), none);
            for (const p of ['README.md', 'docs/page.html', 'scripts/design_tokens.py'])
                deepEqual(plan(p), {...none, python: true});
            deepEqual(plan('meta-harness/meta-harness-cli/src/main.rs'), {...none, python: true, rust: ['meta-harness-cli']});
            deepEqual(plan('meta-harness/meta-harness-core/src/lib.rs'),
                {python: true, rust: ['liquid-bridge-library', 'liquid-cli', 'liquid_bridge', 'meta-harness-cli', 'meta-harness-core'], flutter: ['test']});
            deepEqual(plan('liquid/liquid-bridge-library/src/lib.rs').flutter, ['test']);
            deepEqual(plan('liquid/liquid-cli/skills/liquid-apps/SKILL.md').flutter, ['test']);
            deepEqual(plan('scripts/css-reference.mjs').flutter, ['test']);
            ok(plan('Cargo.lock').rust.includes('liquid-core'));
            ok(plan('liquid/hexane/src/raw.rs').rust.includes('liquid-core'));
            ok(plan('liquid/liquid-app-runtime/AUTHORING.md', 'liquid/liquid-cli/src/main.rs').rust.includes('liquid-app-runtime'));
            ok(plan('THIRD_PARTY_NOTICES.md').rust.includes('meta-harness-core'));
        """], check=True)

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

    def test_macos_runs_the_tests_that_use_the_host_themselves_and_the_one_that_loads_the_bridge(self):
        subprocess.run(["node", "--input-type=module", "-e", """
            import {deepEqual, throws} from 'node:assert/strict';
            import { platformTests } from './scripts/gate.mjs';
            const use = {
              'test/a_test.dart': "import 'core_library.dart';",
              'test/b_test.dart': "import 'dart:io';\\nvariant: TargetPlatformVariant.only(.macOS)\\nInkPlatform.recognize = x;\\nFile('unused');",
              'test/core_workspace_test.dart': "import 'core_library.dart';",
            };
            const own = ["}, skip: !Platform.isMacOS);", "@TestOn('mac-os')", "test('x', testOn: 'mac-os', y);",
              "await Process.run('open', []);", "Directory.systemTemp.createTempSync();",
              "File(path).lengthSync();", "Directory('${kit.folder}/a').createSync();"];
            own.forEach((source, i) => { use[`test/own${i}_test.dart`] = source; });
            deepEqual(platformTests(use), ['test/core_workspace_test.dart', ...own.map((_, i) => `test/own${i}_test.dart`)]);
            delete use['test/core_workspace_test.dart'];
            throws(() => platformTests(use), /core_workspace_test/);
        """], check=True)

    def test_invalid_base_and_suite_cannot_pass(self):
        for args in [["--plan", "missing-ref"], ["--ci", "typo"]]:
            self.assertNotEqual(subprocess.run(["node", "scripts/gate.mjs", *args], capture_output=True).returncode, 0)
