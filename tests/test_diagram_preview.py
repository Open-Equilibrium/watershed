import json
import subprocess
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "liquid/app/assets/previews/mermaid.js"
PROGRAM = """
import { readFileSync } from 'node:fs';
import { createContext, runInContext } from 'node:vm';
const { width, height, hardware, software } = JSON.parse(readFileSync(0, 'utf8'));
const canvas = () => {
  let chosen = hardware;
  return {
    getContext: (_, { willReadFrequently = false } = {}) => {
      if (willReadFrequently) chosen = software;
      return { drawImage() {}, fillRect() {} };
    },
    toDataURL: () => chosen,
  };
};
const world = createContext({
  document: { createElement: canvas },
  Image: class { async decode() {} },
  XMLSerializer: class { serializeToString() { return '<svg/>'; } },
  pele: { render: () => ({ svg: '<svg/>', width, height }) },
});
runInContext(`${readFileSync(process.argv[1], 'utf8')};Object.assign(globalThis, { startDiagrams })`, world);
const style = { maxWidth: '100%', removeProperty() {}, setProperty() {} };
world.cleanDiagram = () => ({ setAttribute() {}, style });
world.startDiagrams({}, (message) => console.log(JSON.stringify(message)))
  .draw({ source: 'flowchart LR', colors: {}, room: 600, density: 2, font: 'serif', mono: 'monospace', large: false });
"""


class DiagramPreviewTest(unittest.TestCase):
    def drawn(self, width=160, height=64, hardware="data:,", software="data:image/png;base64,cGljdHVyZQ=="):
        case = json.dumps({"width": width, "height": height, "hardware": hardware, "software": software})
        done = subprocess.run(["node", "--input-type=module", "-e", PROGRAM, str(SCRIPT)], check=True, encoding="utf-8", capture_output=True, input=case)
        return json.loads(done.stdout)

    def test_a_diagram_is_drawn_without_usable_graphics(self) -> None:
        told = self.drawn()
        self.assertEqual((told["type"], told.get("image")), ("drawn", "cGljdHVyZQ=="))

    def test_an_empty_picture_is_a_failure_that_names_what_was_drawn(self) -> None:
        self.assertEqual(self.drawn(software="data:,"), {
            "type": "failed", "again": True,
            "message": "The diagram gave no picture (canvas 320 × 128, drawing 160 × 64, scale 2)."})
        self.assertIn("drawing unknown × 64, scale NaN", self.drawn(width="unknown", software="data:,")["message"])


if __name__ == "__main__":
    unittest.main()
