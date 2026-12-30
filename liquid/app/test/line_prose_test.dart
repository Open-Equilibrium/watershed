import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/editing/line_field.dart';
import 'package:liquid/src/editing/line_history.dart';
import 'package:liquid/src/editing/line_look.dart';
import 'package:liquid/src/editing/lines.dart';

import 'line_kit.dart';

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
    ValueChanged<Object?>? onHover,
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
          height: .fill,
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
        .chip(0, SizedBox.square(dimension: 10), tag: 'icon'),
        LinePiece(4, _faint, 'link'),
      ]),
      onHover: (tag) => heard.add('over $tag'),
      onTag: (tag) => heard.add('$tag'),
    );
    final rect = field.rectOf(const TextRange(start: 4, end: 8))!;
    expect(rect.width, greaterThanOrEqualTo(40));
    final mouse = await tester.createGesture(kind: .mouse);
    await mouse.addPointer(location: .zero);
    await mouse.moveTo(rect.center);
    await mouse.moveTo(rect.centerRight + const Offset(20, 0));
    expect(heard, ['over link', 'over null']);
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

  testWidgets('in prose the caret is as tall as the letters', (tester) async {
    final kit = LineKit('one');
    final field = await show(tester, kit);
    final Rect(:top, :height) = field.caretRect!;
    expect(height, 10);
    expect(top - tester.getTopLeft(find.byType(LineField)).dy, 5);
  });

  testWidgets('a drag that leaves can be taken over', (tester) async {
    final kit = LineKit('one two three');
    var out = false;
    await show(tester, kit, onDrag: (_) => out);
    final top = tester.getTopLeft(find.byType(LineField));
    final mouse = await tester.startGesture(
      top + const Offset(1, 10),
      kind: .mouse,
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
    await tester.tapAt(at, kind: .mouse, buttons: kSecondaryButton);
    await tester.pump();
    expect(asked, at);
    expect(kit.text.selection.textInside(kit.text.text), 'two');
    expect(find.text('Copy'), findsNothing);
  }, variant: TargetPlatformVariant.only(.macOS));
}
