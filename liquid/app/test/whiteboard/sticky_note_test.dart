import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/theme/tokens.g.dart';
import 'package:liquid/src/whiteboard/board.dart';

void main() {
  test('a sticky note\'s text is 16 px while it fits, and shrinks step by step to 10 px', () {
    const side = 160.0;
    final sizes = [
      for (var words = 1; words <= 40; words++)
        noteFontSize(List.filled(words, 'Lisbon').join(' '), side, side, false),
    ];
    expect(sizes.first, 16);
    expect(sizes.last, 10);
    expect(sizes.any((size) => size > 10 && size < 16), isTrue);
    for (var at = 1; at < sizes.length; at++) {
      expect(
        sizes[at],
        lessThanOrEqualTo(sizes[at - 1]),
        reason: 'longer text, smaller font',
      );
    }
  });

  test(
    'a sticky note has five pastel colours, yellow first, each its own token',
    () {
      expect(noteColors, [
        InkName.yellow,
        InkName.pink,
        InkName.blue,
        InkName.green,
        InkName.purple,
      ]);
      final palette = WsPalette.light;
      expect(noteColor(palette, InkName.yellow), palette.noteYellow);
      expect(noteColor(palette, InkName.purple), palette.notePurple);
      expect({
        for (final name in noteColors) noteColor(palette, name),
      }, hasLength(5));
    },
  );
}
