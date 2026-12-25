import unittest
from pathlib import Path
from scripts import code_comments as comments


class CodeComments(unittest.TestCase):
    def test_literals_and_interpolation(self):
        for suffix, source, expected in [
            ("c", 'puts("// s"); /* end */', ["/* end */"]),
            ("ts", "type T = {}; // one\nconst s = '// s'; /* two */", ["// one", "/* two */"]),
            ("rs", 'r#"// "# /* a /* b */ */\n/// item', ["/* a /* b */ */", "/// item"]),
            ("dart", "'// ${x /* in */}' // end", ["/* in */", "// end"]),
            ("mjs", '`// ${f("//")}`; const a = /"/; /* one /* */', ["/* one /* */"]),
            ("swift", r'#"// "# "// \(a["//"])" // end', ["// end"]),
            ("ps1", "'#' <# a #> # b", ["<# a #>", "# b"]),
            ("py", '#!/bin/python\n"""doc"""\nx="#" # end', ['"""doc"""', "# end"]),
            ("sh", "cat <<A <<B # one\n# data\nA\n# data\nB\necho $# '# s' # two", ["# one", "# two"]),
        ]:
            self.assertEqual([c for _, c in comments.find_comments("a." + suffix, source)], expected, suffix)
        self.assertEqual(comments.find_comments("a.rs", "\n\n// here"), [(3, "// here")])

    def test_only_product_sources_are_comment_free(self):
        for path in [".codex/a.py", ".agents/a.py", "liquid/third-party/a/src/lib.rs", "frb_generated.rs", "lib/src/rust/api/a.dart",
                     "a.g.dart", "GeneratedPluginRegistrant.swift", "README.md"]:
            self.assertFalse(comments.is_checked(path), path)
        self.assertTrue(comments.is_checked("lib/main.dart"))
        self.assertEqual(comments.repository_comments(Path.cwd()), [])
