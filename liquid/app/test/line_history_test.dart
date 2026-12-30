import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/editing/line_history.dart';

TextEditingValue _at(String text, int offset, [TextRange? composing]) =>
    TextEditingValue(
      text: text,
      selection: .collapsed(offset: offset),
      composing: composing ?? .empty,
    );

void main() {
  group('undo', () {
    late LineHistory history;
    late TextEditingValue now;

    void edit(int start, int end, String inserted, {bool composing = false}) {
      final at = start + inserted.length;
      final next = _at(
        now.text.replaceRange(start, end, inserted),
        at,
        composing ? TextRange(start: start, end: at) : null,
      );
      history.record(
        (
          start: start,
          removed: now.text.substring(start, end),
          inserted: inserted,
        ),
        now,
        next,
      );
      now = next;
    }

    void start(String text, {bool byKind = false}) {
      history = byKind
          ? LineHistory(together: const Duration(seconds: 1), byKind: true)
          : LineHistory();
      addTearDown(history.dispose);
      now = _at(text, text.length);
    }

    testWidgets('takes back what was typed together, with its caret', (
      tester,
    ) async {
      start('ab');
      edit(2, 2, 'c');
      edit(3, 3, 'd');
      edit(3, 4, '');
      await tester.pump(const Duration(seconds: 1));
      edit(0, 0, 'x');
      edit(4, 4, 'y');

      now = history.undo(now.text)!;
      expect(now, _at('abc', 3));
      now = history.undo(now.text)!;
      expect(now, _at('ab', 2));
      expect(history.undo(now.text), isNull);
      now = history.redo(now.text)!;
      expect(now, _at('abc', 3));
      now = history.redo(now.text)!;
      expect(now, _at('xabcy', 5));
      expect(history.canRedo, isFalse);
    });

    testWidgets('restores backward deletions in their order', (tester) async {
      start('ab');
      edit(1, 2, '');
      edit(0, 1, '');
      expect(history.undo(now.text)!.text, 'ab');
    });

    testWidgets('keeps a single action apart from later typing', (
      tester,
    ) async {
      start('a', byKind: true);
      history.single(() => edit(1, 1, 'b'));
      edit(2, 2, 'c');
      expect(history.undo(now.text)!.text, 'ab');

      start('ab', byKind: true);
      edit(2, 2, 'c');
      edit(2, 3, '');
      expect(history.undo(now.text)!.text, 'abc');
    });

    testWidgets('starts anew at a seal, and with a text it does not know', (
      tester,
    ) async {
      start('a');
      edit(1, 1, 'b');
      history.seal();
      edit(2, 2, 'c');
      history.open(now.text);
      now = history.undo(now.text)!;
      expect(now.text, 'ab');
      history.open('other');
      expect(history.canUndo, isFalse);
      expect(history.canRedo, isFalse);
    });
  });

  test('a field without steps of its own records nothing', () {
    final history = NoLineHistory()
      ..record((start: 0, removed: '', inserted: 'a'), _at('', 0), _at('a', 1));
    expect(history.canUndo, isFalse);
  });
}
