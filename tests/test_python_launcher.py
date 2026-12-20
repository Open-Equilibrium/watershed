import subprocess
import unittest


class PythonLauncher(unittest.TestCase):
    def test_usage_and_target_exit(self):
        for args, status, message in [([], 2, "usage:"), (["-c", "import tomllib; exit(7)"], 7, "")]:
            result = subprocess.run(["node", "scripts/run-python.mjs", *args], capture_output=True, text=True)
            self.assertEqual(result.returncode, status, result.stderr)
            self.assertIn(message, result.stderr)

    def test_only_missing_or_incompatible_interpreters_allow_fallback(self):
        subprocess.run(["node", "--input-type=module", "-e", """
            import assert from 'node:assert/strict';
            import {runPython} from './scripts/run-python.mjs';
            const missing = {error:{code:'ENOENT'}}, ok = {status:0}, old = {status:1};
            for (const [platform, results, expected, order] of [
              ['win32', [old,missing,ok,{status:7}], 7, 'py python3 python python'],
              ['win32', [ok,{status:7}], 7, 'py py'],
              ['win32', [{signal:'SIGTERM'}], 1, 'py'],
              ['linux', [{error:{code:'EACCES'}}], 1, 'python3'],
              ['linux', [missing,old], 127, 'python3 python'],
              ['linux', [missing,ok,ok], 0, 'python3 python python'],
            ]) {
              const calls = [];
              const status = runPython(['target'], {platform, stderr:{write(){}}, spawnSync(cmd,args) {
                calls.push(cmd);
                if (cmd === 'py') assert.equal(args.shift(), '-3');
                assert.equal(args[0], calls.at(-2) === cmd ? 'target' : '-c');
                return results.shift();
              }});
              assert.equal(status, expected);
              assert.equal(calls.join(' '), order);
            }
        """], check=True)
