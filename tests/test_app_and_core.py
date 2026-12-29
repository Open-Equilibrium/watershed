import unittest
from pathlib import Path

from scripts import app_and_core


class AppAndCore(unittest.TestCase):
    def test_a_bridge_function_the_app_never_names_is_found(self):
        api = "liquid/liquid-bridge/src/api/terminal.rs"
        sources = {
            api: "impl A {\n    pub fn terminal_open(&self) {}\n    pub async fn terminal_clear() {}\n"
            "    #[frb(ignore)]\n    pub fn inner_use() {}\n    pub(crate) fn hidden() {}\n}\n"
            '#[frb(rust2dart(dart_type = "String", dart_code = "{}"))]\npub fn encode_name() {}\n'
            '#[frb(dart2rust(dart_type = "String", dart_code = "{}"))]\npub fn decode_name() {}\n',
            "liquid/app/lib/src/agent/terminal.dart": "void open() => session.terminalOpen();",
            "liquid/app/lib/src/rust/api/terminal.dart": "void terminalClear();",
            "liquid/app/test/terminal_test.dart": "void main() => terminalClear();",
        }
        self.assertEqual(
            app_and_core.unused_bridge_functions(sources), [f"{api}:3: the app never uses terminal_clear"]
        )
        to_come = frozenset({"terminal_clear", "terminal_open"})
        self.assertEqual(
            app_and_core.unused_bridge_functions(sources, to_come),
            ["terminal_open no longer waits for its app part"],
        )

    def test_a_sentence_in_both_languages_is_found_once_per_file(self):
        sentence = "Liquid can't read the file it needs."
        rust = 'const A: &str = "Liquid can\'t read \\\n    the file it needs.";'
        dart = "const a = 'Liquid can\\'t read the file it needs.';\nconst b = 'too short';"
        sources = {
            "liquid/liquid-core/src/a.rs": rust + 'const B: &str = "too short";',
            "liquid/liquid-core/src/tests/b.rs": 'const C: &str = "Only a test of the core says this.";',
            "liquid/app/lib/src/a.dart": dart + "\nconst c = 'Only a test of the core says this.';",
            "liquid/app/test/a_test.dart": dart,
        }
        self.assertEqual(
            app_and_core.sentences_in_both(sources),
            [f"liquid/app/lib/src/a.dart:1: {sentence!r} also stands in liquid/liquid-core/src/a.rs:1"],
        )

    def test_the_app_uses_the_whole_bridge_and_repeats_no_sentence(self):
        self.assertEqual(app_and_core.problems(Path.cwd()), [])
