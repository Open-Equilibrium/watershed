import contextlib
import io
import subprocess
import sys
import tempfile
import textwrap
import unittest
from pathlib import Path

from git_fixture import git_environment
from scripts import module_boundaries

ROOT = Path(__file__).resolve().parents[1]
PACKAGE = '[package]\nname = "{}"\nversion = "0.1.0"\nedition = "2021"\n'

FIXTURE = {
    "Cargo.toml": """
        [workspace]
        members = ["meta-harness/meta-harness-core", "liquid/liquid-bridge"]
        [workspace.dependencies]
        db = { package = "rusqlite", version = "1" }
        core = { package = "liquid-core", path = "liquid/liquid-core" }
    """,
    "meta-harness/meta-harness-core/Cargo.toml": PACKAGE.format("meta-harness-core")
    + "[target.'cfg(windows)'.build-dependencies]\ncore = { workspace = true }",
    "liquid/liquid-core/Cargo.toml": PACKAGE.format("liquid-core") + "[dependencies]\ndb = { workspace = true }",
    "liquid/liquid-bridge/Cargo.toml": PACKAGE.format("liquid_bridge")
    + '[dependencies]\nlc = { package = "liquid-core", path = "../liquid-core" }\n'
    + '[dev-dependencies]\nmeta-harness-core = { path = "../../meta-harness/meta-harness-core" }',
    "meta-harness/meta-harness-core/src/lib.rs": "",
    "liquid/liquid-core/src/lib.rs": "",
    "liquid/liquid-bridge/src/lib.rs": "",
    "docs/architecture.md": """
        ## Rust workspace crates

        ```mermaid
        flowchart TD
          L[liquid_bridge] --> LC[liquid-core]
          M[meta-harness-core] --> LC
          L --> M --> LC
          %% L --> M
          L --> Z
        flowchart TD
        ```
    """,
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
    "liquid/app/lib/src/format.dart": "export 'rust/api.dart';\nexport 'r\\u0075st/api.dart';\nexport '%72ust/api.dart';",
    "liquid/app/lib/src/five/main.dart": "part '../six/p.dart';\nimport '../one/${x}.dart';\nimport '../one/' 'a.dart';",
    "liquid/app/lib/src/six/p.dart": "part of '../five/main.dart';",
    "liquid/app/lib/src/seven.dart": "import 'four.dart';\n" + "'${" * 2000,
    "liquid/app/lib/src/rust/api.dart": "import '../three.dart';",
    "liquid/app/lib/src/theme/tokens.g.dart": "import '../four.dart';",
    "scripts/module_cycles.txt": "liquid-app: one -> two\nliquid-app: gone -> away\n",
}

URI = module_boundaries.URI_RULE
EXPECTED = [
    "liquid/app/lib/src/five/main.dart:1: part ../six/p.dart lies outside the five area",
    f"liquid/app/lib/src/five/main.dart:2: {URI.format('import')}",
    "liquid/app/lib/src/five/main.dart:3: import URI must be a single string",
    f"liquid/app/lib/src/format.dart:2: {URI.format('export')}",
    f"liquid/app/lib/src/format.dart:3: {URI.format('export')}",
    "liquid/app/lib/src/seven.dart:2: only annotations and directives may precede the first declaration",
    "docs/architecture.md:7: write one 'A[crate] --> B[crate]' edge per line",
    "docs/architecture.md:8: write one 'A[crate] --> B[crate]' edge per line",
    "docs/architecture.md:10: the graph starts with exactly one 'flowchart TD' line",
    "docs/architecture.md:9: every node needs a [crate] label",
    "crate edge meta-harness-core -> liquid-core is forbidden: Meta-Harness works without Liquid (VISION.md, ADR-0215)",
    "liquid-core depends on rusqlite, which only liquid-app-runtime, liquid-storage, meta-harness-core may use: "
    "SQL stays in the storage crates and the confined worker",
    "liquid-app: format -> rust is forbidden: shared UI does not use the generated bindings",
    "new cyclic dependency liquid-app: three -> one",
    "new cyclic dependency liquid-app: two -> one",
    "new cyclic dependency liquid-app: two -> three",
    "fixed cyclic dependency liquid-app: gone -> away: run with --prune to drop it from scripts/module_cycles.txt",
    "scripts/module_cycles.txt gained liquid-app: gone -> away; it may only shrink",
]
SHARED_BINDINGS = [
    ("export 'rust/api.dart';", None),
    ("export'rust/api.dart';", None),
    ('import"rust/api.dart" as api;', None),
    ("export 'package:liquid/src/rust/api.dart';", None),
    ("export r'./rust/../rust/api.dart';", None),
    ("\ufeffexport 'rust/api.dart';", None),
    ("#!/usr/bin/env dart\nexport 'rust/api.dart';", None),
    ("@A(b: ')')\n@x.y\nlibrary z;\n/* a */ // b\nimport 'package:flutter/widgets.dart';\nexport 'rust/api.dart';", None),
    ("export 'dart:io' if (dart.library.io) 'rust/api.dart';", None),
    ("export 'r\\u0075st/api.dart';", 1),
    ("export '%72ust/api.dart';", 1),
    ("export 'package:liq\\u0075id/src/rust/api.dart';", 1),
    ("export 'package:%6ciquid/src/rust/api.dart';", 1),
    ("export 'package:./liquid/src/rust/api.dart';", 1),
    ("export 'package:liquid/../liquid/src/rust/api.dart';", 1),
    ("export 'package:liquid/src/./rust/api.dart';", 1),
    ("export 'package:liquid//src/rust/api.dart';", 1),
    ("export 'package:liq-uid/src/rust/api.dart';", 1),
    ("export '../src/./rust/api.dart';", None),
    ("export '/src/rust/api.dart';", 1),
    ("export '//src/rust/api.dart';", 1),
    ("export 'rust//api.dart';", 1),
    ("export '../../src/rust/api.dart';", 1),
    ("export '../../lib/src/rust/api.dart';", 1),
    ("export 'dart:io' if (dart.library.io) '../../src/rust/api.dart';", 1),
    ("export 'RUST/api.dart';", 1),
    ("export 'package:liquid/src/Rust/api.dart';", 1),
    ("export 'PACKAGE:liquid/src/rust/api.dart';", 1),
    ("export 'file:///liquid/app/lib/src/rust/api.dart';", 1),
    ("export 'package:liquid/src/' 'rust/api.dart';", 1),
    ("export 'rust/${x}.dart';", 1),
    ('export """rust/api.dart""";', 1),
    ("\ufeff\ufeffexport 'rust/api.dart';", 1),
    ("library;\n; export 'rust/api.dart';", 2),
    ("#!x\n#!y\nexport 'rust/api.dart';", 2),
]
EXTERNAL = ["dart:io", "dart:_internal", "package:flutter/widgets.dart", "package:flutter_rust_bridge/flutter_rust_bridge.dart"]
GRAMMAR = [
    ("library;", []),
    ("library a.b;", []),
    ("@a @b.c @d.e(1, ')') import 'x';", [("import", "x")]),
    ("import 'x';", [("import", "x")]),
    ("import'x';", [("import", "x")]),
    ('import"x" as a;', [("import", "x")]),
    ("import r'x' deferred as a show b, c hide d;", [("import", "x")]),
    ("import 'x' if (a.b) 'y' if (c == 'z') 'w';", [("import", "x"), ("import", "y"), ("import", "w")]),
    ("export'x' show a;", [("export", "x")]),
    ("part 'x';", [("part", "x")]),
    ("part of a.b;", []),
    ("part of 'x';", []),
    ("import 'x'; class A {}", [("import", "x")]),
    ("import 'x'; (int, int) r = (1, 2);", [("import", "x")]),
    ("import 'x'; void main() { import; }", [("import", "x")]),
    ("export '/x';", [("export", "/x")]),
    ("import '../../x' if (a) '//y';", [("import", "../../x"), ("import", "//y")]),
    ("import;", [("error", "import needs a string URI here")]),
    ("export a;", [("error", "export needs a string URI here")]),
    ("part ;", [("error", "part needs a string URI here")]),
    ("import 'x' if (a) ;", [("import", "x"), ("error", "import needs a string URI here")]),
    ("import 'x' if a 'y';", [("import", "x"), ("error", "expected '('")]),
    ("import 'x' if (a == b) 'y';", [("import", "x"), ("error", "expected a string after '=='")]),
    ("import 'x' 'y';", [("error", "import URI must be a single string")]),
    ("import 'x' as;", [("import", "x"), ("error", "expected a name")]),
    ("export 'x' as a;", [("export", "x"), ("error", "expected ';'")]),
    ("import 'x'", [("import", "x"), ("error", "expected ';'")]),
    ("library a.;", [("error", "expected a name")]),
    ("@a(", [("error", "an annotation is not closed")]),
    ("@;", [("error", "expected a name")]),
    ("; import 'x';", [("error", "only annotations and directives may precede the first declaration")]),
    ("'x'; import 'y';", [("error", "only annotations and directives may precede the first declaration")]),
]
ADVERSARIAL = ["'${", "'${'", "\"${ {", "/*", "/* /*", "'\\", "r'''", "@", "@a(", "@a.", "import", "import '", "x(", "int f() =>"]


def write_fixture(root: Path) -> None:
    for path, text in FIXTURE.items():
        (root / path).parent.mkdir(parents=True, exist_ok=True)
        (root / path).write_text(textwrap.dedent(text).strip() + "\n", encoding="utf-8")


def git(root: Path, *arguments: str) -> None:
    subprocess.run(["git", *arguments], cwd=root, check=True, capture_output=True, env=git_environment())


def commit(root: Path) -> None:
    git(root, "add", "-A")
    git(root, "-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm", "step")
    git(root, "update-ref", "refs/remotes/origin/main", "HEAD")


class ModuleBoundariesTest(unittest.TestCase):
    def test_the_repository_keeps_its_boundaries(self) -> None:
        base, problems = module_boundaries.base_baseline(ROOT)
        self.assertEqual(problems + module_boundaries.problems(ROOT, base), [])

    def test_reports_crate_engine_syntax_and_cycle_violations(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            write_fixture(root)
            self.assertEqual(module_boundaries.problems(root, {"liquid-app: one -> two"}), EXPECTED)
            with contextlib.redirect_stdout(io.StringIO()) as output:
                self.assertEqual(module_boundaries.main(["--report"], root), 1)
            self.assertIn("Dart files over", output.getvalue())
            for graph in ("L[a] --> M[b]\n", ""):
                (root / "docs/architecture.md").write_text(f"## Rust workspace crates\n```mermaid\n{graph}```\n")
                self.assertEqual(
                    module_boundaries.documented_crate_edges(root)[1],
                    ["docs/architecture.md:3: the graph starts with exactly one 'flowchart TD' line"],
                )
            (root / "Cargo.toml").write_text("[workspace\n", encoding="utf-8")
            self.assertTrue(module_boundaries.crate_edges(root)[2][0].startswith("cargo metadata failed: "))

    def test_the_baseline_only_shrinks_against_its_base(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            write_fixture(root)
            baseline = root / module_boundaries.BASELINE
            baseline.unlink()
            git(root, "init", "-q")
            commit(root)
            self.assertEqual(module_boundaries.base_baseline(root), (None, []))
            (root / module_boundaries.CHECKER).write_text("", encoding="utf-8")
            commit(root)
            self.assertIn("is missing at", module_boundaries.base_baseline(root)[1][0])
            baseline.write_text("liquid-app: one -> two\nliquid-app: x -> y\n", encoding="utf-8")
            commit(root)
            for content, gained in (
                ("liquid-app: one -> two\nliquid-app: two -> one\nliquid-app: x -> y\n", ["liquid-app: two -> one"]),
                ("liquid-app: two -> one\nliquid-app: x -> y\n", ["liquid-app: two -> one"]),
                ("liquid-app: one -> two\n", []),
            ):
                with self.subTest(content):
                    baseline.write_text(content, encoding="utf-8")
                    with contextlib.redirect_stdout(io.StringIO()) as output:
                        module_boundaries.main([], root)
                    self.assertEqual(
                        [line for line in output.getvalue().splitlines() if "gained" in line],
                        [f"{module_boundaries.BASELINE} gained {edge}; it may only shrink" for edge in gained],
                    )
            baseline.write_text("liquid-app: one -> two\nliquid-app: x -> y\n", encoding="utf-8")
            with contextlib.redirect_stdout(io.StringIO()):
                module_boundaries.main(["--prune"], root)
            self.assertEqual(baseline.read_text(encoding="utf-8"), "liquid-app: one -> two\n")
            git(root, "update-ref", "-d", "refs/remotes/origin/main")
            self.assertIn("no merge base", module_boundaries.base_baseline(root)[1][0])

    def test_every_spelling_of_a_shared_ui_binding_import_is_caught(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            source = root / "liquid/app/lib/src/format.dart"
            source.parent.mkdir(parents=True)
            for text, error_line in SHARED_BINDINGS:
                with self.subTest(text):
                    source.write_text(text, encoding="utf-8")
                    edges, problems = module_boundaries.dart_area_edges(root)
                    if error_line is None:
                        self.assertEqual((edges, problems), ({("format", "rust")}, []))
                    else:
                        self.assertTrue(problems)
                        for problem in problems:
                            self.assertTrue(problem.startswith(f"liquid/app/lib/src/format.dart:{error_line}: "))
            source.write_text("".join(f"import '{uri}';\n" for uri in EXTERNAL), encoding="utf-8")
            self.assertEqual(module_boundaries.dart_area_edges(root), (set(), []))

    def test_only_the_limited_reader_reaches_the_formula_parser(self) -> None:
        only = "only src/latex.dart uses flutter_math_fork: its parser has no limits of its own"
        passed_on = "src/latex.dart passes on flutter_math_fork: its parser has no limits of its own"
        parser = "'package:flutter_math_fork/tex.dart';\n"
        for path, directive, problems in (
            ("src/latex.dart", "import", []),
            ("src/latex.dart", "export", [passed_on]),
            ("src/workspace/math_block.dart", "import", [only]),
            ("src/workspace/latex.dart", "import", [only]),
            ("src/rust/frb_generated.dart", "import", []),
            ("formulas.dart", "import", [only]),
            ("formulas.dart", "export", [only]),
            ("latex.dart", "import", [only]),
            ("tools/formulas.dart", "import", [only]),
        ):
            with self.subTest(path=path, directive=directive), tempfile.TemporaryDirectory() as directory:
                file = Path(directory) / "liquid/app/lib" / path
                file.parent.mkdir(parents=True)
                file.write_text(f"import 'package:flutter/widgets.dart';\n{directive} {parser}", encoding="utf-8")
                self.assertEqual(
                    module_boundaries.dart_area_edges(Path(directory)),
                    (set(), [f"liquid/app/lib/{path}:2: {problem}" for problem in problems]),
                )

    def test_the_directive_grammar_consumes_every_uri_or_names_the_error(self) -> None:
        for text, expected in GRAMMAR:
            with self.subTest(text):
                self.assertEqual([entry[:2] for entry in module_boundaries.dart_directives(text)], expected)

    def test_reading_unterminated_dart_always_finishes(self) -> None:
        program = (
            "import sys; from scripts import module_boundaries as m\n"
            "for text in sys.argv[1:]:\n"
            "    m.dart_directives(text); m.functions(m.blank(text))\n"
        )
        subprocess.run([sys.executable, "-c", program, *ADVERSARIAL], cwd=ROOT, check=True, timeout=20)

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
        found = module_boundaries.functions(module_boundaries.blank(source))
        self.assertEqual([(name, source[start:end].count("\n") + 1) for start, end, name in found], [("build", 7), ("count", 3)])
        self.assertEqual(
            sorted([(5, "b"), (7, "c"), (5, "a")], key=module_boundaries._ranked), [(7, "c"), (5, "a"), (5, "b")]
        )


if __name__ == "__main__":
    unittest.main()
