import json
import os
import signal
import subprocess
import tomllib
import unittest
from pathlib import Path

RUNNER = ["node", "scripts/run-isolated-rust-test.mjs", "node", "-e"]


class Isolation(unittest.TestCase):
    def test_members_use_private_temporary_homes_and_keep_exit_status(self):
        runner = tomllib.loads(Path(".cargo/test-isolation.toml").read_text())["target"]["cfg(all())"]["runner"]
        for member in tomllib.loads(Path("Cargo.toml").read_text())["workspace"]["members"]:
            self.assertEqual([runner[0], (Path(member) / runner[1]).resolve()], ["node", Path(RUNNER[1]).resolve()])
        script = """
            const home = process.env.WATERSHED_TEST_USER_HOME;
            console.log(JSON.stringify([home,require('fs').existsSync(home),process.argv.slice(1)]));
            process.exitCode = 23;
        """
        result = subprocess.run([*RUNNER, script, "a b", "c"], capture_output=True, timeout=30,
                                env=os.environ | {"WATERSHED_TEST_USER_HOME": "sentinel"})
        self.assertEqual(result.returncode, 23, result.stderr)
        home, exists, args = json.loads(result.stdout)
        self.assertTrue(Path(home).is_absolute() and not Path(home).parent.exists())
        self.assertEqual((exists, args), (os.name != "nt", ["a b", "c"]))

    @unittest.skipIf(os.name == "nt", "nextest ends the whole job on Windows")
    def test_a_stopped_test_leaves_no_process_behind(self):
        script = """
            const stubborn = "process.on('SIGTERM',()=>{});setTimeout(()=>{},60000);console.log(process.pid)";
            process.on('SIGTERM',()=>{});
            setTimeout(()=>{},60000);
            require('child_process').spawn(process.execPath,['-e',stubborn],{detached:true,stdio:'inherit'});
        """
        with subprocess.Popen([*RUNNER, script], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL) as runner:
            left = int(runner.stdout.readline())
            try:
                runner.terminate()
                self.assertEqual(runner.wait(timeout=30), 128 + signal.SIGKILL)
            finally:
                if runner.poll() is None:
                    runner.kill()
                try:
                    os.kill(left, signal.SIGKILL)
                    self.fail("the test's own process still ran")
                except ProcessLookupError:
                    pass
