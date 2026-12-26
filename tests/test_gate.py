import subprocess
import unittest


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
                {python: true, rust: ['liquid-cli', 'liquid_bridge', 'meta-harness-cli', 'meta-harness-core'], flutter: ['test']});
            deepEqual(plan('liquid/liquid-cli/skills/liquid-apps/SKILL.md').flutter, ['test']);
            deepEqual(plan('scripts/css-reference.mjs').flutter, ['test']);
            ok(plan('Cargo.lock').rust.includes('liquid-core'));
        """], check=True)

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

    def test_many_flutter_files_share_programs_that_stay_small(self):
        subprocess.run(["node", "--input-type=module", "-e", """
            import {deepEqual, equal, ok} from 'node:assert/strict';
            import { merge } from './scripts/flutter-tests.mjs';
            const files = count => Array.from({length: count}, (_, i) => ({path: `test/a${i}_test.dart`, size: 100}));
            for (const [count, programs] of [[2, 2], [40, 3], [46, 4], [358, 24]]) {
                const parts = merge(files(count));
                equal(parts.length, programs);
                ok(parts.every(part => part.length <= 15));
                deepEqual(parts.flat().sort(), files(count).map(({path}) => path).sort());
            }
        """], check=True)

    def test_invalid_base_and_suite_cannot_pass(self):
        for args in [["--plan", "missing-ref"], ["--ci", "typo"]]:
            self.assertNotEqual(subprocess.run(["node", "scripts/gate.mjs", *args], capture_output=True).returncode, 0)
