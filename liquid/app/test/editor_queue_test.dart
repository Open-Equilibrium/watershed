import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/section/section_editor.dart';

import 'page_kit.dart';

class _Typed {
  final lines = <String>[''];
  int line = 0;
  int column = 0;

  void insert(String text) {
    lines[line] = lines[line].replaceRange(column, column, text);
    column += text.length;
  }

  void enter() {
    final tail = lines[line].substring(column);
    lines[line] = lines[line].substring(0, column);
    lines.insert(++line, tail);
    column = 0;
  }

  void backspace() {
    if (column > 0) {
      final last = lines[line].substring(0, column).characters.last;
      lines[line] = lines[line].replaceRange(column - last.length, column, '');
      column -= last.length;
    } else if (line > 0) {
      final text = lines.removeAt(line);
      column = lines[--line].length;
      lines[line] += text;
    }
  }
}

enum _End { stay, leave, quit }

void main() {
  for (final end in _End.values) {
    testWidgets(
      'typing with slow answers stores what was typed, then ${end.name}',
      (tester) async {
        final kit = PageKit();
        await kit.show(tester, const []);
        final fake = kit.fake;
        var answer = 0;
        fake.delay = () => Duration(milliseconds: 5 * (answer++ % 4));

        SectionEditorState focused() => tester
            .stateList<SectionEditorState>(find.byType(SectionEditor))
            .singleWhere((editor) => editor.focus.hasFocus);
        void input(TextEditingValue value) =>
            tester.testTextInput.updateEditingValue(value);
        TextEditingValue inserted(String text, {TextRange? composing}) {
          final value = focused().currentTextEditingValue!;
          final at = value.selection.baseOffset;
          return TextEditingValue(
            text: value.text.replaceRange(at, at, text),
            selection: TextSelection.collapsed(offset: at + text.length),
            composing: composing ?? TextRange.empty,
          );
        }

        final typed = _Typed();
        await tester.tap(section(0));
        await tester.pump();
        input(inserted('a'));
        typed.insert('a');
        const script = [
          'enter',
          'b',
          'é',
          'backspace',
          'ni',
          'c',
          'enter',
          'backspace',
          'backspace',
          'd',
        ];
        for (final step in script) {
          await tester.pump(const Duration(milliseconds: 7));
          switch (step) {
            case 'enter':
              await tester.sendKeyEvent(LogicalKeyboardKey.enter);
              typed.enter();
            case 'backspace':
              await tester.sendKeyEvent(LogicalKeyboardKey.backspace);
              typed.backspace();
            case 'ni':
              final before = focused().currentTextEditingValue!;
              final at = before.selection.baseOffset;
              input(
                inserted(
                  'ni',
                  composing: TextRange(start: at, end: at + 2),
                ),
              );
              await tester.pump(const Duration(milliseconds: 7));
              input(
                TextEditingValue(
                  text: before.text.replaceRange(at, at, '你'),
                  selection: TextSelection.collapsed(offset: at + 1),
                ),
              );
              typed.insert('你');
            default:
              input(inserted(step));
              typed.insert(step);
          }
        }
        if (end == _End.leave) await tester.tap(find.byTooltip('Settings'));
        if (end == _End.quit) {
          var drained = false;
          kit.workspace.drain().then((_) => drained = true);
          for (var wait = 0; wait < 200 && !drained; wait++) {
            await tester.pump(const Duration(milliseconds: 20));
          }
          expect(drained, isTrue);
          expect(fake.textsOf(kit.page), typed.lines);
          return;
        }
        for (var frame = 0; frame < 300; frame++) {
          await tester.pump(const Duration(milliseconds: 16));
        }
        await tester.pumpAndSettle();
        expect(fake.textsOf(kit.page), typed.lines);
        if (end == _End.stay) {
          final field = focused();
          expect(field.currentTextEditingValue!.text, typed.lines[typed.line]);
          expect(
            field.currentTextEditingValue!.selection.baseOffset,
            typed.column,
          );
        }
      },
    );
  }
}
