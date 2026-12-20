import tempfile
import textwrap
import unittest
from pathlib import Path

from scripts import module_boundaries

ROOT = Path(__file__).resolve().parents[1]

FIXTURE = {
    "Cargo.toml": """
        [workspace]
        members = ["meta-harness/meta-harness-core", "liquid/liquid-core", "liquid/liquid-bridge"]
    """,
    "meta-harness/meta-harness-core/Cargo.toml": '[package]\nname = "meta-harness-core"',
    "liquid/liquid-core/Cargo.toml": """
        [package]
        name = "liquid-core"
        [target.'cfg(unix)'.dependencies]
        rusqlite = "1"
    """,
    "liquid/liquid-bridge/Cargo.toml": """
        [package]
        name = "liquid_bridge"
        [dependencies]
        core = { package = "liquid-core", path = "../liquid-core" }
        [dev-dependencies]
        meta-harness-core = { path = "../../meta-harness/meta-harness-core" }
    """,
    "docs/architecture.md": """
        ## Rust workspace crates

        ```mermaid
        flowchart TD
          L[liquid_bridge] --> M[meta-harness-core]
        ```
    """,
    "meta-harness/meta-harness-core/src/lib.rs": "mod service;",
    "meta-harness/meta-harness-core/src/service.rs": "",
    "liquid/liquid-core/src/lib.rs": "mod a;\nmod b;\nmod c;\nmod d;\npub use c::{Thing, nested::Other};",
    "liquid/liquid-core/src/a.rs": "use crate::{b::{self, Y}, d as _};",
    "liquid/liquid-core/src/b.rs": 'fn f() -> &str { super::Thing::new(); "crate::d" }',
    "liquid/liquid-core/src/c.rs": "use super::a;\n#[cfg(test)]\nmod tests {\n    use crate::b;\n}",
    "liquid/liquid-core/src/d.rs": "",
    "liquid/liquid-bridge/src/lib.rs": "pub mod api;\nmod convert;",
    "liquid/liquid-bridge/src/api/mod.rs": "pub mod x;\npub mod y;",
    "liquid/liquid-bridge/src/api/x.rs": "use super::y::Z;",
    "liquid/liquid-bridge/src/api/y.rs": "pub fn z() { crate::api::x::run() }",
    "liquid/liquid-bridge/src/convert.rs": "use crate::api::x::A;",
    "liquid/app/lib/src/one/a.dart": "import '../two/b.dart';",
    "liquid/app/lib/src/two/b.dart": "import 'package:liquid/src/one/a.dart';\nimport 'dart:io';",
    "liquid/app/lib/src/three.dart": "import 'one/a.dart';",
    "liquid/app/lib/src/rust/api.dart": "import '../three.dart';",
    "scripts/module_cycles.txt": "liquid-core: a -> b\nliquid-app: gone -> away\n",
}


class ModuleBoundariesTest(unittest.TestCase):
    def test_the_repository_keeps_its_boundaries(self) -> None:
        self.assertEqual(module_boundaries.problems(ROOT), [])

    def test_reports_crate_engine_and_cycle_violations(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            for path, text in FIXTURE.items():
                (root / path).parent.mkdir(parents=True, exist_ok=True)
                (root / path).write_text(textwrap.dedent(text).strip() + "\n", encoding="utf-8")
            self.assertEqual(
                module_boundaries.problems(root),
                [
                    "crate edge liquid_bridge -> liquid-core is missing from docs/architecture.md",
                    "docs/architecture.md shows crate edge liquid_bridge -> meta-harness-core, which no manifest has",
                    "liquid-core depends on rusqlite, which only liquid-storage, meta-harness-core may use",
                    "new cyclic dependency liquid-app: one -> two",
                    "new cyclic dependency liquid-app: two -> one",
                    "new cyclic dependency liquid-core: b -> c",
                    "new cyclic dependency liquid-core: c -> a",
                    "new cyclic dependency liquid_bridge: api::x -> api::y",
                    "new cyclic dependency liquid_bridge: api::y -> api::x",
                    "fixed cyclic dependency liquid-app: gone -> away: run with --prune to drop it from scripts/module_cycles.txt",
                ],
            )


if __name__ == "__main__":
    unittest.main()
