import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'line_kit.dart';

void main() {
  Future<void> drag(WidgetTester tester, Offset from, Offset to) async {
    final mouse = await tester.startGesture(from, kind: .mouse);
    await tester.pump(const Duration(seconds: 1));
    await mouse.moveTo(from + const Offset(10, 0));
    await mouse.moveTo(to);
    for (var frame = 0; frame < 200; frame++) {
      await tester.pump(const Duration(milliseconds: 20));
    }
    await mouse.up();
    await tester.pumpAndSettle();
  }

  testWidgets('dragging past the sides scrolls long lines along', (
    tester,
  ) async {
    final kit = LineKit('${'word ' * 30}end\nshort');
    await kit.show(tester, lineApp(kit.field(wrap: false)));
    await drag(tester, const Offset(31, 10), const Offset(230, 10));
    expect(
      kit.text.selection,
      const TextSelection(baseOffset: 3, extentOffset: 153),
    );
    final caret = lineField(tester).rectAt(150)!;
    expect(caret.left, inInclusiveRange(0, 200));
    await drag(tester, caret.center, Offset(-30, caret.center.dy));
    expect(kit.text.selection.extentOffset, 0);
    expect(lineField(tester).rectAt(0)!.left, inInclusiveRange(0, 200));
  });
}
