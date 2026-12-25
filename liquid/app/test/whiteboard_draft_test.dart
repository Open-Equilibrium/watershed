import 'dart:math' as math;
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/drawing.dart';
import 'package:liquid/src/theme/tokens.g.dart';
import 'package:liquid/src/whiteboard/board.dart';
import 'package:liquid/src/whiteboard/board_controller.dart';
import 'package:liquid/src/whiteboard/board_painter.dart';
import 'package:liquid/src/whiteboard/board_picture.dart';
import 'package:liquid/src/whiteboard/ink_geometry.dart';

import 'core_kit.dart';

BridgeElement _line(
  double y, {
  BridgePen pen = .fountain,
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

List<BridgeElement> _everyKind() => [
  for (var at = 0; at < 6; at++) _line(40.0 + at * 17),
  _line(74, pen: .highlighter, color: InkName.yellow),
  _line(80, pen: .highlighter, color: InkName.yellow),
  newElement(
    .shape,
    frame: const .fromLTWH(90, 50, 120, 70),
    rotation: 0.4,
    color: InkName.data2,
    width: 2,
    shape: .ellipse,
  ),
  newElement(
    .text,
    frame: const .fromLTWH(70, 130, 160, 30),
    color: InkName.text,
    width: 1,
    text: 'Written',
  ),
  newElement(
    .note,
    frame: const .fromLTWH(210, 90, 90, 90),
    color: InkName.yellow,
    width: 1,
    text: 'A note',
  ),
];

const _drafting = Draft(eraser: Offset(150, 90), eraserRadius: 12);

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

  for (final count in [30, 500]) {
    testWidgets('a pen move over $count strokes draws only the new one', (
      tester,
    ) async {
      await show(tester, [
        for (var at = 0; at < count; at++) _line(20.0 + at % 200),
      ]);
      expect(canvas, paintsExactlyCountTimes(#drawPath, count));
      final at = tester.getTopLeft(canvas) + const Offset(60, 60);
      final pen = await tester.startGesture(at, kind: .mouse);
      for (var move = 1; move <= 3; move++) {
        await pen.moveTo(at + Offset(move * 20, 5));
        await tester.pump();
        expect(canvas, paintsExactlyCountTimes(#drawPath, 1));
        expect(canvas, paintsExactlyCountTimes(#drawImage, 1));
      }
      final size = tester.getSize(canvas) * tester.view.devicePixelRatio;
      expect(kept(tester).bytes, size.width.ceil() * size.height.ceil() * 4);
      await pen.up();
      await tester.pumpAndSettle();
      expect(canvas, paintsExactlyCountTimes(#drawPath, count + 1));
      expect(kept(tester).bytes, 0);
    });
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

  testWidgets('what is drawn is as sharp and as new as without the picture', (
    tester,
  ) async {
    final board = await show(tester, _everyKind());
    const size = Size(333.4, 211.7);

    Future<Uint8List> pixels(
      double ratio,
      WsPalette ws,
      BoardPicture? kept,
    ) async {
      final recorder = ui.PictureRecorder();
      final into = Canvas(recorder)
        ..scale(ratio)
        ..drawColor(ws.card, .src);
      BoardPainter(
        board: board,
        ws: ws,
        draft: _drafting,
        hidden: const {},
        editing: null,
        dots: true,
        pixelRatio: ratio,
        kept: kept,
      ).paint(into, size);
      final image = recorder.endRecording().toImageSync(
        (size.width * ratio).ceil(),
        (size.height * ratio).ceil(),
      );
      final bytes = await tester.runAsync(image.toByteData);
      image.dispose();
      return bytes!.buffer.asUint8List();
    }

    final picture = BoardPicture();
    addTearDown(picture.drop);
    Future<void> same(String step, double ratio, WsPalette ws) async {
      final wide = (size.width * ratio).ceil();
      final high = (size.height * ratio).ceil();
      final wanted = await pixels(ratio, ws, null);
      expect(wanted.toSet().length, greaterThan(20), reason: step);
      for (final round in ['first', 'second', 'third']) {
        final shown = await pixels(ratio, ws, picture);
        var most = 0;
        for (var at = 0; at < wanted.length; at++) {
          final pixel = at ~/ 4;
          if (pixel % wide >= wide - 1 || pixel ~/ wide >= high - 1) continue;
          most = math.max(most, (wanted[at] - shown[at]).abs());
        }
        expect(most, lessThan(40), reason: '$step, $round time');
      }
      expect(picture.bytes, isPositive, reason: step);
    }

    for (final ratio in [1.0, 1.5, 2.0, 2.625, 3.0]) {
      for (final zoom in [0.37, 1.0, 1.73, 4.0]) {
        board
          ..origin = const Offset(41.3, 27.9)
          ..zoom = zoom;
        await same('zoom $zoom at $ratio', ratio, .light);
      }
    }
    board.zoom = 1;
    await same('dark', 2, .dark);
    await same('light again', 2, .light);
    board.pan(const Offset(-7.3, 4.1));
    await same('moved', 2, .light);
    final before = board.elements;
    board.elements = before.sublist(2);
    await same('erased', 2, .light);
    board.elements = [...before];
    await same('undone', 2, .light);
    kit.change(
      mutation(
        .editDrawing,
        page: kit.page,
        block: board.view.block,
        drawing: BridgeDrawingEdit(
          add: [_line(60, color: InkName.data2)],
          change: const [],
          remove: [before.first.id!],
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(board.elements.first.id, isNot(before.first.id));
    await same('changed by another writer', 2, .light);
    board.style = .clean;
    await same('drawn straight', 2, .light);
  });
}
