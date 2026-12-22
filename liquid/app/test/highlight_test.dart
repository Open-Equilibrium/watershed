import 'dart:math';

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
        theme: liquidTheme(Brightness.light),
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

  test('an edited code has the colors of the same code read anew', () {
    final random = Random(3);
    const parts = ['/*', '*/', '\n', '"""', '"', ' if ', '// /*', '\n\n', 'x'];
    var text = 'if x\n/* a\nb */ if\n"""\nc\n""" 1';
    final lines = Lines(text);
    final colours = LineColours('dart')..follow(lines, null);
    for (var step = 0; step < 500; step++) {
      final start = random.nextInt(text.length + 1);
      final end = min(text.length, start + random.nextInt(5));
      final inserted = parts[random.nextInt(parts.length)];
      final removed = text.substring(start, end);
      text = text.replaceRange(start, end, inserted);
      colours.follow(
        lines,
        lines.change(text, (
          start: start,
          removed: removed,
          inserted: inserted,
        )),
      );
      final anew = LineColours('dart')..follow(Lines(text), null);
      expect(
        [
          for (var line = 0; line < lines.count; line++)
            colours.of(lines, line),
        ],
        [for (var line = 0; line < lines.count; line++) anew.of(lines, line)],
        reason: 'step $step: $text',
      );
    }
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
