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
        for data, status, output in [
            (record().replace("\n", "\r\n") + excluded, 0, "85.00%"),
            (record(hit=84), 1, "84.00%"),
            (record(hit=90) + record("src/session/session_state", 0) + excluded, 1, "45.00%"),
            *((case, 1, "") for case in [excluded, record(hit="x"), record(hit=101), "LF:99\n" + record(),
              record(total=2**53), record(total=2**53-1) + record(), record().replace("LH:85", ""),
              record() + "SF:b", "SF:b\n" + record()])]:
            path.write_text(data, newline="")
            result = subprocess.run(["node", "scripts/check-dart-coverage.mjs", path], capture_output=True, text=True)
            self.assertEqual(result.returncode, status, data)
            self.assertTrue(output in result.stdout if output else not result.stdout, data)
