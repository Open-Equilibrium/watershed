import contextlib
import io
import subprocess
import tempfile
import textwrap
import unittest
from pathlib import Path

from git_fixture import git_environment
from scripts import module_boundaries

ROOT = Path(__file__).resolve().parents[1]

FIXTURE = {
    "Cargo.toml": """
        [workspace]
        members = ["meta-harness/meta-harness-core", "liquid/liquid-core", "liquid/liquid-bridge", "extra/*"]
        [workspace.dependencies]
        db = { package = "rusqlite", version = "1" }
        core = { package = "liquid-core", path = "liquid/liquid-core" }
    """,
    "meta-harness/meta-harness-core/Cargo.toml": """
        [package]
        name = "meta-harness-core"
        [target.'cfg(windows)'.build-dependencies]
        core = { workspace = true }
    """,
    "liquid/liquid-core/Cargo.toml": """
        [package]
        name = "liquid-core"
        [dependencies]
        db = { workspace = true }
    """,
    "liquid/liquid-bridge/Cargo.toml": """
        [package]
        name = "liquid_bridge"
        [dependencies]
        lc = { package = "liquid-core", path = "../liquid-core" }
        [dev-dependencies]
        meta-harness-core = { path = "../../meta-harness/meta-harness-core" }
    """,
    "docs/architecture.md": """
        ## Rust workspace crates

        ```mermaid
        flowchart TD
          L[liquid_bridge] --> LC[liquid-core]
          M[meta-harness-core] --> LC
          L --> M --> LC
          %% L --> M
          L --> Z
        ```
    """,
    "meta-harness/meta-harness-core/src/lib.rs": "mod service;",
    "meta-harness/meta-harness-core/src/service.rs": "use crate::*;",
    "liquid/liquid-core/src/lib.rs": """
        mod a;
        mod b;
        mod c;
        mod d;
        #[cfg(windows)]
        mod e;
        #[cfg(test)]
        mod tests;
        pub use c::{Thing, nested::Other};
    """,
    "liquid/liquid-core/src/a.rs": """
        use crate::{b::{self, Y}, d as _};
        use crate as root;
        fn f() { root::e::go(); }
    """,
    "liquid/liquid-core/src/b.rs": """
        fn f() -> &'static str {
            super::Thing::new();
            let _ = '"';
            /* crate::a /* nested */ crate::a */
            // crate::a
            stringify!(crate::a::f);
            r#"crate::a"#
        }
    """,
    "liquid/liquid-core/src/c.rs": """
        use super::a;
        #[cfg(test)]
        fn helper() { crate::b::f(); }
        #[cfg(test)]
        mod tests {
            use crate::b;
        }
        pub mod nested {
            pub struct Other;
            pub fn g() { super::super::d::h(); }
        }
    """,
    "liquid/liquid-core/src/d.rs": "",
    "liquid/liquid-core/src/d/unlinked.rs": "use crate::a;",
    "liquid/liquid-core/src/e.rs": "use crate::a::X;",
    "liquid/liquid-core/src/tests.rs": "use crate::d::Z;\nuse crate::a::Q;",
    "liquid/liquid-bridge/src/lib.rs": "pub mod api;\nmod convert;\nmod frb_generated;",
    "liquid/liquid-bridge/src/api/mod.rs": "pub mod x;\npub mod y;",
    "liquid/liquid-bridge/src/api/x.rs": "use super::y::Z;\nuse crate::frb_generated::W;",
    "liquid/liquid-bridge/src/api/y.rs": "pub fn z() { crate::api::x::run() }",
    "liquid/liquid-bridge/src/convert.rs": "use crate::api::x::A;",
    "liquid/liquid-bridge/src/frb_generated.rs": "use crate::api::x;",
    "liquid/app/lib/src/one/a.dart": 'import "../two/b.dart";',
    "liquid/app/lib/src/two/b.dart": """
        @Deprecated('x')
        library;
        import 'package:liquid/src/three.dart'
            if (dart.library.io == '../four.dart') 'package:liquid/src/one/a.dart';
        /* import '../four.dart'; */
        import 'dart:io';
        final s = '''
        import '../four.dart';
        ''';
    """,
    "liquid/app/lib/src/three.dart": "import 'one/a.dart';",
    "liquid/app/lib/src/four.dart": "import 'two/b.dart';",
    "liquid/app/lib/src/format.dart": "export 'rust/api.dart';",
    "liquid/app/lib/src/five/main.dart": "part '../six/p.dart';\nimport '../one/${x}.dart';",
    "liquid/app/lib/src/six/p.dart": "part of '../five/main.dart';",
    "liquid/app/lib/src/rust/api.dart": "import '../three.dart';",
    "liquid/app/lib/src/theme/tokens.g.dart": "import '../four.dart';",
    "scripts/module_cycles.txt": "liquid-core: a -> b\nliquid-app: gone -> away\n",
}

EXPECTED = [
    "Cargo.toml: member pattern extra/* is not supported; list each crate",
    "docs/architecture.md:7: write one 'A[crate] --> B[crate]' edge per line",
    "docs/architecture.md:8: write one 'A[crate] --> B[crate]' edge per line",
    "docs/architecture.md:9: every node needs a [crate] label",
    "crate edge meta-harness-core -> liquid-core is forbidden: Meta-Harness works without Liquid (VISION.md, ADR-0215)",
    "liquid-core depends on rusqlite, which only liquid-storage, meta-harness-core may use: SQL stays in the storage crates",
    "{root}/meta-harness/meta-harness-core/src/service.rs:1: a glob import of the crate root is not supported",
    "{root}/liquid/app/lib/src/five/main.dart:1: part ../six/p.dart lies outside the five area",
    "{root}/liquid/app/lib/src/five/main.dart:2: a import needs a plain string URI",
    "liquid-app: format -> rust is forbidden: shared UI does not use the generated bindings",
    "new cyclic dependency liquid-app: one -> two",
    "new cyclic dependency liquid-app: three -> one",
    "new cyclic dependency liquid-app: two -> one",
    "new cyclic dependency liquid-app: two -> three",
    "new cyclic dependency liquid-core: a -> e",
    "new cyclic dependency liquid-core: b -> c",
    "new cyclic dependency liquid-core: c -> a",
    "new cyclic dependency liquid-core: e -> a",
    "new cyclic dependency liquid_bridge: api::x -> api::y",
    "new cyclic dependency liquid_bridge: api::y -> api::x",
    "fixed cyclic dependency liquid-app: gone -> away: run with --prune to drop it from scripts/module_cycles.txt",
    "scripts/module_cycles.txt gained liquid-app: gone -> away; it may only shrink",
]


def write_fixture(root: Path) -> None:
    for path, text in FIXTURE.items():
        (root / path).parent.mkdir(parents=True, exist_ok=True)
        (root / path).write_text(textwrap.dedent(text).strip() + "\n", encoding="utf-8")


def git(root: Path, *arguments: str) -> None:
    subprocess.run(["git", *arguments], cwd=root, check=True, capture_output=True, env=git_environment())


class ModuleBoundariesTest(unittest.TestCase):
    def test_the_repository_keeps_its_boundaries(self) -> None:
        base, problems = module_boundaries.base_baseline(ROOT)
        self.assertEqual(problems + module_boundaries.problems(ROOT, base), [])

    def test_reports_crate_engine_syntax_and_cycle_violations(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory).resolve()
            write_fixture(root)
            self.assertEqual(
                module_boundaries.problems(root, {"liquid-core: a -> b"}),
                [line.format(root=root) for line in EXPECTED],
            )

    def test_the_baseline_only_shrinks_against_its_base(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory).resolve()
            write_fixture(root)
            baseline = root / module_boundaries.BASELINE
            baseline.write_text("liquid-core: a -> b\nliquid-core: x -> y\n", encoding="utf-8")
            git(root, "init", "-q")
            git(root, "add", "-A")
            git(root, "-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm", "base")
            git(root, "update-ref", "refs/remotes/origin/main", "HEAD")
            for content, gained in (
                ("liquid-core: a -> b\nliquid-core: b -> c\nliquid-core: x -> y\n", ["liquid-core: b -> c"]),
                ("liquid-core: b -> c\nliquid-core: x -> y\n", ["liquid-core: b -> c"]),
                ("liquid-core: a -> b\n", []),
            ):
                with self.subTest(content):
                    baseline.write_text(content, encoding="utf-8")
                    with contextlib.redirect_stdout(io.StringIO()) as output:
                        module_boundaries.main([], root)
                    self.assertEqual(
                        [line for line in output.getvalue().splitlines() if "gained" in line],
                        [f"{module_boundaries.BASELINE} gained {edge}; it may only shrink" for edge in gained],
                    )
            baseline.write_text("liquid-core: a -> b\nliquid-core: x -> y\n", encoding="utf-8")
            with contextlib.redirect_stdout(io.StringIO()):
                module_boundaries.main(["--prune"], root)
            self.assertEqual(baseline.read_text(encoding="utf-8"), "liquid-core: a -> b\n")

    def test_the_size_audit_measures_blocks_and_arrow_bodies(self) -> None:
        source = textwrap.dedent(
            """
            Widget build(BuildContext context) {
              final text = '}}}';
              return switch (kind) {
                Kind one => Text(text),
                _ => const SizedBox(),
              };
            }
            int get count =>
                items.length +
                1;
            """
        )
        found = module_boundaries._functions(module_boundaries.blank(source, module_boundaries.DART_TOKEN), ".dart")
        self.assertEqual([(name, source[start:end].count("\n") + 1) for start, end, name in found], [("build", 7), ("count", 3)])
        self.assertEqual(
            sorted([(5, "b"), (7, "c"), (5, "a")], key=module_boundaries._ranked), [(7, "c"), (5, "a"), (5, "b")]
        )


if __name__ == "__main__":
    unittest.main()
