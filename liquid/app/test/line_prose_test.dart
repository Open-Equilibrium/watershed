import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/editing/line_field.dart';
import 'package:liquid/src/editing/line_history.dart';
import 'package:liquid/src/editing/line_look.dart';
import 'package:liquid/src/editing/lines.dart';

import 'focus_kit.dart';
import 'line_kit.dart';
import 'mac_input.dart';

const _faint = TextStyle(color: Color(0xFF00FF00));

LineLooks _only(List<LinePiece> pieces) =>
    (line, _) => line == 0 ? LineLook(pieces: pieces) : const LineLook();

void main() {
  Future<LineFieldState> show(
    WidgetTester tester,
    LineKit kit, {
    LineLooks? look,
    LineHistory? history,
    void Function(TextChange, TextEditingValue)? onEdit,
    void Function(Object, bool)? onHover,
    ValueChanged<Object>? onTag,
    bool Function(Offset)? onDrag,
    ValueChanged<Offset>? onMenu,
  }) async {
    await kit.show(
      tester,
      lineApp(
        LineField(
          controller: kit.text,
          focusNode: kit.focus,
          style: lineStyle,
          height: LineHeight.fill,
          prose: true,
          look: look,
          history: history,
          onEdit: onEdit,
          onHover: onHover,
          onTag: onTag,
          onDrag: onDrag,
          onMenu: onMenu,
        ),
      ),
    );
    return lineField(tester);
  }

  testWidgets('pieces the text does not hold move the caret, not the text', (
    tester,
  ) async {
    final kit = LineKit('a bold b');
    Future<double> caretAt(int offset, {required bool passed}) async {
      final field = await show(
        tester,
        kit,
        look: _only([
          const LinePiece(2),
          const LinePiece.drawn('**', _faint, passed: true),
          const LinePiece(4),
          LinePiece.drawn('**', _faint, passed: passed),
        ]),
      );
      kit.text.selection = TextSelection.collapsed(offset: offset);
      await tester.pump();
      return field.caretRect!.left;
    }

    expect(await caretAt(2, passed: false), 40);
    expect(await caretAt(6, passed: false), 80);
    expect(await caretAt(6, passed: true), 100);
    expect(await caretAt(7, passed: false), 110);
    expect(find.textContaining('**bold**', findRichText: true), findsOneWidget);

    final top = tester.getTopLeft(find.byType(LineField));
    Future<TextPosition> tap(double x) async {
      await tester.tapAt(top + Offset(x, 10));
      await tester.pump(const Duration(seconds: 1));
      return kit.text.selection.extent;
    }

    expect(
      await tap(82),
      const TextPosition(offset: 6, affinity: TextAffinity.upstream),
    );
    expect(await tap(97), const TextPosition(offset: 6));
    expect((await tap(73)).offset, 5);
    final system = MacInput(tester)..hear();
    await system.type('x');
    expect(kit.text.text, 'a bolxd b');
  });

  testWidgets('a tagged piece says when it is pointed at and tapped', (
    tester,
  ) async {
    final kit = LineKit('see link now');
    final heard = <String>[];
    final field = await show(
      tester,
      kit,
      look: _only(const [
        LinePiece(4),
        LinePiece.chip(0, SizedBox.square(dimension: 10), tag: 'icon'),
        LinePiece(4, _faint, 'link'),
      ]),
      onHover: (tag, over) => heard.add('$tag $over'),
      onTag: (tag) => heard.add('$tag'),
    );
    final rect = field.rectOf(const TextRange(start: 4, end: 8))!;
    expect(rect.width, greaterThanOrEqualTo(40));
    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    await mouse.addPointer(location: Offset.zero);
    await mouse.moveTo(rect.center);
    await mouse.moveTo(rect.centerRight + const Offset(20, 0));
    expect(heard, ['link true', 'link false']);
    await mouse.removePointer();
    heard.clear();
    await tester.tapAt(rect.center);
    await tester.pump(const Duration(seconds: 1));
    expect(heard, ['link']);
    expect(kit.text.selection.isCollapsed, isTrue);
    await tester.tapAt(rect.centerRight + const Offset(20, 0));
    await tester.pump(const Duration(seconds: 1));
    expect(heard, ['link']);
  });

  testWidgets('a soft break starts a row and stays one line', (tester) async {
    final kit = LineKit('one\u2028two\u2028\nthree');
    final field = await show(tester, kit);
    Rect at(int offset) => field.rectAt(offset)!;
    expect(at(4).left, at(0).left);
    expect(at(4).top, at(0).top + 20);
    expect(at(9).top, greaterThan(at(4).top + 20));
    kit.text.selection = const TextSelection.collapsed(offset: 1);
    await key(tester, LogicalKeyboardKey.arrowDown);
    expect(kit.text.selection.extentOffset, 5);
    kit.text.selection = const TextSelection.collapsed(offset: 9);
    await key(tester, LogicalKeyboardKey.backspace);
    expect(kit.text.text, 'one\u2028two\u2028three');
    final system = MacInput(tester)..hear();
    await system.type('x');
    expect(kit.text.text, 'one\u2028two\u2028xthree');
  }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

  testWidgets('in prose the caret is as tall as the letters', (tester) async {
    final kit = LineKit('one');
    final field = await show(tester, kit);
    final Rect(:top, :height) = field.caretRect!;
    expect(height, 10);
    expect(top - tester.getTopLeft(find.byType(LineField)).dy, 5);
  });

  testWidgets('an edit says exactly what changed, once it is in place', (
    tester,
  ) async {
    final kit = LineKit('aaa');
    final heard = <(TextChange, String, String)>[];
    await show(
      tester,
      kit,
      onEdit: (change, before) {
        heard.add((change, before.text, kit.text.text));
        if (change.inserted == '#') {
          kit.text.value = const TextEditingValue(
            text: 'title',
            selection: TextSelection.collapsed(offset: 0),
          );
        }
      },
    );
    kit.text.selection = const TextSelection.collapsed(offset: 1);
    await tester.pump();
    final system = MacInput(tester)..hear();
    await system.type('a');
    expect(heard, [((start: 1, removed: '', inserted: 'a'), 'aaa', 'aaaa')]);
    heard.clear();
    await system.type('#');
    expect(kit.text.text, 'title');
    expect(heard.map((heard) => heard.$3), ['aa#aa', 'title']);
    heard.clear();
    kit.text.selection = const TextSelection.collapsed(offset: 3);
    await tester.pump();
    expect(heard, isEmpty);
  });

  testWidgets('a field without steps of its own takes nothing back', (
    tester,
  ) async {
    final kit = LineKit('one');
    final history = NoLineHistory();
    await show(tester, kit, history: history);
    kit.text.selection = const TextSelection.collapsed(offset: 3);
    await tester.pump();
    final system = MacInput(tester)..hear();
    await system.type('x');
    await tester.pump(const Duration(seconds: 5));
    expect(kit.text.text, 'onex');
    expect(history.canUndo, isFalse);
    await chord(tester, LogicalKeyboardKey.metaLeft, LogicalKeyboardKey.keyZ);
    expect(kit.text.text, 'onex');
  }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

  testWidgets('a drag that leaves can be taken over', (tester) async {
    final kit = LineKit('one two three');
    var out = false;
    await show(tester, kit, onDrag: (_) => out);
    final top = tester.getTopLeft(find.byType(LineField));
    final mouse = await tester.startGesture(
      top + const Offset(1, 10),
      kind: PointerDeviceKind.mouse,
    );
    await mouse.moveBy(const Offset(30, 0));
    await tester.pump();
    final held = kit.text.selection;
    expect(held, const TextSelection(baseOffset: 0, extentOffset: 3));
    out = true;
    await mouse.moveBy(const Offset(40, 0));
    await tester.pump();
    expect(kit.text.selection, held);
    out = false;
    await mouse.moveBy(const Offset(10, 0));
    await tester.pump();
    expect(kit.text.selection.extentOffset, 8);
    await mouse.up();
  });

  testWidgets('the owner may show its own menu', (tester) async {
    final kit = LineKit('one two');
    Offset? asked;
    await show(tester, kit, onMenu: (at) => asked = at);
    final at = tester.getTopLeft(find.byType(LineField)) + const Offset(55, 10);
    await tester.tapAt(
      at,
      kind: PointerDeviceKind.mouse,
      buttons: kSecondaryButton,
    );
    await tester.pump();
    expect(asked, at);
    expect(kit.text.selection.textInside(kit.text.text), 'two');
    expect(find.text('Copy'), findsNothing);
  }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));
}
