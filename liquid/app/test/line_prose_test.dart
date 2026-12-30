import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/editing/line_field.dart';
import 'package:liquid/src/editing/line_look.dart';

import 'line_kit.dart';

const _faint = TextStyle(color: Color(0xFF00FF00));

LineLooks _only(List<LinePiece> pieces) =>
    (line, _) => line == 0 ? LineLook(pieces: pieces) : const LineLook();

void main() {
  Future<LineFieldState> show(
    WidgetTester tester,
    LineKit kit, {
    LineLooks? look,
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
}
