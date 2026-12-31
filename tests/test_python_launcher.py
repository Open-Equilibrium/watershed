import subprocess
import unittest


class PythonLauncher(unittest.TestCase):
    def test_a_failed_check_fails_the_launcher(self):
        result = subprocess.run(["node", "scripts/run-python.mjs", "-c", "exit(7)"])
        self.assertEqual(result.returncode, 7)
