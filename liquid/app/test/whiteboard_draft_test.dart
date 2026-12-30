import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/drawing.dart';
import 'package:liquid/src/rust/third_party/liquid_core.dart';
import 'package:liquid/src/whiteboard/board.dart';
import 'package:liquid/src/whiteboard/board_controller.dart';
import 'package:liquid/src/whiteboard/board_painter.dart';
import 'package:liquid/src/whiteboard/board_picture.dart';
import 'package:liquid/src/whiteboard/ink_geometry.dart';

import 'core_kit.dart';

BridgeElement _line(
  double y, {
  Pen pen = .fountain,
  String color = InkName.data3,
}) {
  final ink = [
    for (var x = 60.0; x <= 260; x += 10)
      InkPoint(x, y + 6 * math.sin(x / 15), 0.3 + x / 600),
  ];
  return newElement(
    .stroke,
    frame: pointsBounds(ink),
    color: color,
    width: 1,
    pen: pen,
    points: packPoints(ink),
  );
}

void main() {
  final kit = CoreKit();
  final canvas = find.byKey(const Key('whiteboard canvas'));

  setUp(() => boardTools.tool = .pen);

  BoardPicture kept(WidgetTester tester) =>
      (tester.widget<CustomPaint>(canvas).painter! as BoardPainter).kept!;

  Future<BoardController> show(
    WidgetTester tester,
    List<BridgeElement> elements,
  ) async {
    await kit.show(tester, [WhiteboardPart(elements)]);
    await tester.tapAt(tester.getTopLeft(canvas) + const Offset(500, 20));
    await tester.pumpAndSettle();
    return kit.boardOf(tester);
  }

  testWidgets('leaving the Page while drawing frees the picture', (
    tester,
  ) async {
    await show(tester, [_line(40)]);
    final at = tester.getTopLeft(canvas) + const Offset(60, 60);
    final pen = await tester.startGesture(at, kind: .mouse);
    await pen.moveTo(at + const Offset(40, 0));
    await tester.pump();
    final picture = kept(tester);
    expect(picture.bytes, isPositive);
    kit.workspace.open.value = null;
    await tester.pumpAndSettle();
    expect(picture.bytes, 0);
    await pen.up();
    await tester.pumpAndSettle();
  });
}
