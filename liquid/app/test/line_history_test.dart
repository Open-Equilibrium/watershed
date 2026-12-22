import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/editing/line_history.dart';

TextEditingValue _at(String text, int offset, [TextRange? composing]) =>
    TextEditingValue(
      text: text,
      selection: TextSelection.collapsed(offset: offset),
      composing: composing ?? TextRange.empty,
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

    testWidgets('is one step for a composition, however long it takes', (
      tester,
    ) async {
      start('');
      edit(0, 0, 'k', composing: true);
      await tester.pump(const Duration(seconds: 1));
      edit(0, 1, 'ka', composing: true);
      await tester.pump(const Duration(seconds: 1));
      edit(0, 2, 'か');
      await tester.pump(const Duration(seconds: 1));
      edit(1, 1, '!');
      expect(history.undo(now.text)!.text, 'か');
      expect(history.undo('か')!.text, '');
    });

    testWidgets('forgets what was undone once something new is typed', (
      tester,
    ) async {
      start('a');
      edit(1, 1, 'b');
      await tester.pump(const Duration(seconds: 1));
      now = history.undo(now.text)!;
      edit(1, 1, 'c');
      await tester.pump(const Duration(seconds: 1));
      expect(history.canRedo, isFalse);
      expect(history.undo(now.text)!.text, 'a');
    });

    testWidgets('restores deletions made forwards and backwards', (
      tester,
    ) async {
      start('abcdef');
      edit(5, 6, '');
      edit(4, 5, '');
      edit(0, 1, '');
      edit(0, 1, '');
      expect(now.text, 'cd');
      now = history.undo(now.text)!;
      expect(now.text, 'abcdef');
      expect(history.redo(now.text)!.text, 'cd');
    });

    testWidgets('keeps apart what is a step of its own', (tester) async {
      start('a', byKind: true);
      edit(1, 1, 'b');
      history.single(() {
        edit(2, 2, 'c');
        edit(0, 1, 'x');
      });
      edit(3, 3, 'd');
      now = history.undo(now.text)!;
      expect(now.text, 'xbc');
      now = history.undo(now.text)!;
      expect(now.text, 'ab');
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

    testWidgets('can keep typing, deleting and replacing apart', (
      tester,
    ) async {
      start('ab', byKind: true);
      edit(2, 2, 'c');
      await tester.pump(const Duration(milliseconds: 800));
      edit(3, 3, 'd');
      edit(3, 4, '');
      edit(2, 3, '');
      edit(0, 1, 'x');
      expect(now.text, 'xb');
      for (final before in ['ab', 'abcd', 'ab']) {
        now = history.undo(now.text)!;
        expect(now.text, before);
      }
      expect(history.canUndo, isFalse);

      start('', byKind: true);
      edit(0, 0, 'k', composing: true);
      edit(0, 1, 'ka', composing: true);
      edit(0, 2, 'か');
      expect(history.undo(now.text)!.text, '');
      expect(history.canUndo, isFalse);
    });
  });
}
