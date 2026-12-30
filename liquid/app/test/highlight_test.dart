import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/editing/lines.dart';
import 'package:liquid/src/highlight.dart';
import 'package:liquid/src/line_colours.dart';
import 'package:liquid/src/theme/theme.dart';

void main() {
  Future<List<(String, Color?)>> pieces(
    WidgetTester tester,
    String language,
    String code,
  ) async {
    late TextSpan span;
    await tester.pumpWidget(
      MaterialApp(
        theme: liquidTheme(.light),
        home: Builder(
          builder: (context) {
            span = highlight(context, code, language: language);
            return const SizedBox.shrink();
          },
        ),
      ),
    );
    expect(span.toPlainText(), code);
    return [
      for (final piece in span.children!.cast<TextSpan>())
        (piece.text!, piece.style?.color),
    ];
  }

  testWidgets('comments and strings over several lines have one color', (
    tester,
  ) async {
    for (final (language, before, whole, after) in [
      ('dart', 'x ', '/* one\n  if "two\n*/', ' y'),
      ('dart', 'x ', '"""one\n if\n"""', ' y'),
      ('python', 'x ', "'''one\n if # \n'''", ' y'),
      ('javascript', 'x ', '`one\n \\` if\n`', ' y'),
      ('html', 'x ', '<!-- one\n<b>\n-->', ' y'),
    ]) {
      final shown = await pieces(tester, language, '$before$whole$after');
      expect([for (final piece in shown) piece.$1], [before, whole, after]);
      expect(shown[1].$2, isNotNull);
    }
  });

  testWidgets('a comment not closed yet reaches to the end', (tester) async {
    final shown = await pieces(tester, 'rust', 'let a;\n/* if\nlet b;');
    expect(shown.last.$1, '/* if\nlet b;');
  });

  test('a key reads the colors of its own line only', () {
    var text = List.filled(5000, 'final a = "b"; // c').join('\n');
    final lines = Lines(text);
    final colours = LineColours('dart')..follow(lines, null);
    final before = colours.linesRead;
    text = text.replaceRange(40010, 40010, 'x');
    colours.follow(
      lines,
      lines.change(text, (start: 40010, removed: '', inserted: 'x')),
    );
    expect(colours.linesRead - before, 1);
  });
}
