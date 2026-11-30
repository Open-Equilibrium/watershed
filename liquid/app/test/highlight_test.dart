import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/highlight.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/code_block.dart';

Map<String, Color?> coloursOf(TextSpan span) => {
  for (final child in span.children ?? const <InlineSpan>[])
    if (child is TextSpan) child.text!: child.style?.color,
};

void main() {
  testWidgets(
    'each language colours its own comments, strings, keywords and numbers',
    (tester) async {
      late BuildContext context;
      await tester.pumpWidget(
        MaterialApp(
          theme: liquidTheme(Brightness.light),
          home: Builder(
            builder: (built) {
              context = built;
              return const SizedBox();
            },
          ),
        ),
      );
      final ws = context.ws;
      final cases = <String, (String, Map<String, Color?>)>{
        'bash': (
          'for f in \$FILES; do echo "\$f" # list\ndone',
          {
            'for': ws.synKw,
            'do': ws.synKw,
            'done': ws.synKw,
            '\$FILES': ws.synNum,
            '"\$f"': ws.synStr,
            '# list': ws.synCom,
          },
        ),
        'c': (
          '#include <a.h>\nint main(void) { return 42; } // note',
          {
            '#include': ws.synKw,
            'int': ws.synKw,
            'return': ws.synKw,
            '42': ws.synNum,
            '// note': ws.synCom,
          },
        ),
        'cpp': (
          'class Box { public: int size = 42; }; // note',
          {
            'class': ws.synKw,
            'public': ws.synKw,
            '42': ws.synNum,
            '// note': ws.synCom,
          },
        ),
        'csharp': (
          'using System;\nstring s = "ok"; int n = 42; // note',
          {
            'using': ws.synKw,
            'string': ws.synKw,
            '"ok"': ws.synStr,
            '42': ws.synNum,
            '// note': ws.synCom,
          },
        ),
        'css': (
          '/* note */\na.link:hover { color: red; margin: 4px; }',
          {
            '/* note */': ws.synCom,
            'a.link:hover': ws.synKw,
            'color': ws.synStr,
            '4px': ws.synNum,
          },
        ),
        'dart': (
          'import "x.dart";\nfinal int n = 42; // note',
          {
            'import': ws.synKw,
            'final': ws.synKw,
            '"x.dart"': ws.synStr,
            '42': ws.synNum,
            '// note': ws.synCom,
          },
        ),
        'go': (
          'func main() { x := 42 } // note',
          {'func': ws.synKw, '42': ws.synNum, '// note': ws.synCom},
        ),
        'html': (
          '<!-- note -->\n<a href="x.html">Link</a>',
          {
            '<!-- note -->': ws.synCom,
            '<a': ws.synKw,
            'href': ws.synNum,
            '"x.html"': ws.synStr,
            '</a': ws.synKw,
          },
        ),
        'java': (
          'public class Main { int n = 42; } // note',
          {
            'public': ws.synKw,
            'class': ws.synKw,
            '42': ws.synNum,
            '// note': ws.synCom,
          },
        ),
        'javascript': (
          'const s = "ok"; // note\nreturn 42;',
          {
            'const': ws.synKw,
            '"ok"': ws.synStr,
            '// note': ws.synCom,
            'return': ws.synKw,
            '42': ws.synNum,
          },
        ),
        'json': (
          '{"name": "Liquid", "count": 42, "ok": true}',
          {
            '"name"': ws.synKw,
            '"Liquid"': ws.synStr,
            '42': ws.synNum,
            'true': ws.synKw,
          },
        ),
        'kotlin': (
          'fun main() { val n = 42 } // note',
          {
            'fun': ws.synKw,
            'val': ws.synKw,
            '42': ws.synNum,
            '// note': ws.synCom,
          },
        ),
        'markdown': (
          '# Title\nSome *em* and `code` [link](x.md)\n- item',
          {
            '# Title': ws.synKw,
            '*em*': ws.synKw,
            '`code`': ws.synStr,
            '[link](x.md)': ws.synStr,
            '-': ws.synNum,
          },
        ),
        'python': (
          '"""Doc."""\ndef f(x):\n    return "ok"  # note\nprint(42)',
          {
            '"""Doc."""': ws.synStr,
            'def': ws.synKw,
            'return': ws.synKw,
            '"ok"': ws.synStr,
            '# note': ws.synCom,
            '42': ws.synNum,
          },
        ),
        'ruby': (
          'def greet(name)\n  puts "hi #{name}" # note\nend',
          {
            'def': ws.synKw,
            'end': ws.synKw,
            '"hi #{name}"': ws.synStr,
            '# note': ws.synCom,
          },
        ),
        'rust': (
          'fn main() { let n = 42; } // note\nlet s = "ok";',
          {
            'fn': ws.synKw,
            'let': ws.synKw,
            '42': ws.synNum,
            '// note': ws.synCom,
            '"ok"': ws.synStr,
          },
        ),
        'sql': (
          "select name from users where id = 42 and name = 'x'; -- note",
          {
            'select': ws.synKw,
            'where': ws.synKw,
            "'x'": ws.synStr,
            '42': ws.synNum,
            '-- note': ws.synCom,
          },
        ),
        'swift': (
          'func f() -> String { return "ok" } // note',
          {
            'func': ws.synKw,
            'return': ws.synKw,
            '"ok"': ws.synStr,
            '// note': ws.synCom,
          },
        ),
        'typescript': (
          'interface User { name: string }\nconst n: number = 42; // note',
          {
            'interface': ws.synKw,
            'const': ws.synKw,
            '42': ws.synNum,
            '// note': ws.synCom,
          },
        ),
        'yaml': (
          '# note\nname: "Liquid"\ncount: 42\nenabled: true',
          {
            '# note': ws.synCom,
            'name': ws.synKw,
            '"Liquid"': ws.synStr,
            'count': ws.synKw,
            '42': ws.synNum,
            'true': ws.synKw,
          },
        ),
      };

      expect(
        cases.keys,
        codeLanguages.map((known) => known.$1).where((id) => id.isNotEmpty),
        reason: 'every language in the picker is covered',
      );
      for (final MapEntry(key: language, value: (code, expected))
          in cases.entries) {
        final coloured = coloursOf(
          highlight(context, code, language: language),
        );
        for (final MapEntry(key: token, value: colour) in expected.entries) {
          expect(
            coloured[token],
            colour,
            reason: '$language: "$token" in $code',
          );
        }
      }
    },
  );

  testWidgets('plain text is not coloured', (tester) async {
    late BuildContext context;
    await tester.pumpWidget(
      MaterialApp(
        theme: liquidTheme(Brightness.light),
        home: Builder(
          builder: (built) {
            context = built;
            return const SizedBox();
          },
        ),
      ),
    );
    final span = highlight(
      context,
      'def f() { return "1" } // 2',
      language: '',
    );
    expect(
      coloursOf(span).values,
      everyElement(isNull),
      reason: 'plain text has no colour',
    );
  });

  test('a file path maps to its language by extension', () {
    expect(languageOf('lib/src/main.dart'), 'dart');
    expect(languageOf('web/App.TSX'), 'typescript');
    expect(languageOf('docs/README.md'), 'markdown');
    expect(languageOf('Makefile'), '');
    expect(languageOf('notes.txt'), '');
  });
}
