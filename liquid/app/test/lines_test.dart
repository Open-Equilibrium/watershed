import 'dart:math';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/editing/lines.dart';

List<Object> _shape(Lines lines) => [
  lines.text,
  lines.longest,
  for (var line = 0; line < lines.count; line++)
    (lines.startOf(line), lines.endOf(line), lines.shown(line)),
];

void main() {
  test('a text knows its lines and the line of each place', () {
    final lines = Lines('one\r\n\ntwo\u2028x\n');
    expect(lines.count, 4);
    expect(
      [for (var line = 0; line < 4; line++) lines.shown(line)],
      ['one', '', 'two x', ''],
    );
    expect(
      [
        for (final at in [0, 4, 5, 6, 11, 12]) lines.lineAt(at),
      ],
      [0, 0, 1, 2, 2, 3],
    );
  });

  test('an edited text has the lines of the same text read anew', () {
    final random = Random(7);
    const parts = ['a', '\n', 'bc\nd', '', '\n\n', 'long line', '\r\n'];
    var text = 'first\nsecond\n\nfourth';
    final lines = Lines(text);
    for (var step = 0; step < 500; step++) {
      final start = random.nextInt(text.length + 1);
      final end = min(text.length, start + random.nextInt(6));
      final inserted = parts[random.nextInt(parts.length)];
      final before = lines.count;
      final removed = text.substring(start, end);
      text = text.replaceRange(start, end, inserted);
      final splice = lines.change(text, (
        start: start,
        removed: removed,
        inserted: inserted,
      ));
      expect(_shape(lines), _shape(Lines(text)), reason: 'step $step');
      expect(lines.count, before - splice.removed + splice.added);
      expect(splice.line, Lines(text).lineAt(start));
    }
  });
}
