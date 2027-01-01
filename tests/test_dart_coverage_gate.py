import subprocess
import tempfile
import unittest
from pathlib import Path


class DartCoverage(unittest.TestCase):
    def test_threshold_exclusions_and_invalid_measurements(self):
        def record(path="a", hit=85, total=100):
            return f"SF:lib/{path}.dart\nLF:{total}\nLH:{hit}\nend_of_record\n"
        excluded = "".join(record(p, 0) for p in ["src/rust/api", "tokens.g", "src/session/backend"])
        path = Path(self.enterContext(tempfile.TemporaryDirectory())) / "lcov.info"
        for data, status in [
            (record() + excluded, 0),
            (record(hit=84), 1),
            (record(hit=90) + record("src/session/session_state", 0) + excluded, 1),
            (excluded, 1),
        ]:
            path.write_text(data)
            result = subprocess.run(["node", "scripts/check-dart-coverage.mjs", path], capture_output=True)
            self.assertEqual(result.returncode, status, data)
