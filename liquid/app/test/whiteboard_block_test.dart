import 'dart:async';
import 'dart:io';
import 'dart:math' as math;

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';

import 'dart:ui' show Tristate;

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/drawing.dart';
import 'package:liquid/src/rust/api/media.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/theme/icons.dart';
import 'package:liquid/src/whiteboard/board.dart';
import 'package:liquid/src/whiteboard/board_controller.dart';
import 'package:liquid/src/whiteboard/board_painter.dart';
import 'package:liquid/src/whiteboard/ink_geometry.dart';
import 'package:liquid/src/workspace/media_block.dart';
import 'package:liquid/src/workspace/paste.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/whiteboard/ink_text.dart';

import 'focus_kit.dart';
import 'page_kit.dart';

final picturePng = Uint8List.fromList(const <int>[
  137,
  80,
  78,
  71,
  13,
  10,
  26,
  10,
  0,
  0,
  0,
  13,
  73,
  72,
  68,
  82,
  0,
  0,
  0,
  4,
  0,
  0,
  0,
  2,
  8,
  2,
  0,
  0,
  0,
  240,
  202,
  234,
  52,
  0,
  0,
  0,
  24,
  73,
  68,
  65,
  84,
  120,
  156,
  99,
  56,
  193,
  16,
  117,
  66,
  46,
  234,
  132,
  77,
  212,
  137,
  168,
  40,
  6,
  100,
  14,
  0,
  136,
  30,
  10,
  121,
  234,
  81,
  139,
  243,
  0,
  0,
  0,
  0,
  73,
  69,
  78,
  68,
  174,
  66,
  96,
  130,
]);

List<Offset> across(double y, {double step = 5}) => [
  for (var x = 100.0; x <= 300; x += step) Offset(x, y),
];

BridgeElement stroke(
  List<Offset> points, {
  Rect? frame,
  String color = InkName.data3,
  BridgePen pen = BridgePen.ball,
}) {
  final ink = [for (final at in points) InkPoint(at.dx, at.dy)];
  return newElement(
    BridgeElementKind.stroke,
    frame: frame ?? pointsBounds(ink),
    color: color,
    width: 1,
    pen: pen,
    points: packPoints(ink),
  );
}

BridgeElement box(Rect frame, String color) =>
    newElement(BridgeElementKind.shape, frame: frame, color: color, width: 1);

Finder textSize(String label) => find.descendant(
  of: find.byKey(const Key('whiteboard text sizes')),
  matching: find.text(label),
);

IconData iconOf(WidgetTester tester, String key) => tester
    .widget<Icon>(
      find.descendant(
        of: find.byKey(ValueKey(key)),
        matching: find.byType(Icon),
      ),
    )
    .icon!;

void main() {
  final kit = PageKit();

  setUp(() {
    boardTools
      ..customInks.clear()
      ..tool = BoardTool.pen
      ..pen = BridgePen.fountain
      ..shape = ShapeKind.snap
      ..wholeEraser = false
      ..highlighterOnly = false;
  });

  Finder board() => find.byKey(const Key('whiteboard'));

  List<BridgeElement> stored() => kit.fake.whiteboards.values.single.elements;

  List<BridgeBlockKind> kinds() => [
    for (final view in kit.fake.views[kit.page]!) view.kind,
  ];

  BridgeDrawingEdit lastEdit() =>
      kit.applied(BridgeMutationKind.editDrawing).last.drawing!;

  Offset screen(WidgetTester tester, Offset at) =>
      tester.getTopLeft(find.byKey(const Key('whiteboard canvas'))) +
      at +
      const Offset(20, 20);

  Future<void> clickAt(WidgetTester tester, Offset at) async {
    await tester.tapAt(screen(tester, at));
    await tester.pumpAndSettle();
  }

  Future<void> focus(WidgetTester tester) =>
      clickAt(tester, const Offset(500, 20));

  Future<void> showFocused(
    WidgetTester tester, [
    List<BridgeElement> elements = const [],
  ]) async {
    await kit.show(tester, [WhiteboardPart(elements)]);
    await focus(tester);
  }

  Future<void> decoded(WidgetTester tester) async {
    await tester.runAsync(pumpEventQueue);
    await tester.pumpAndSettle();
  }

  Future<void> hover(WidgetTester tester) async {
    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    await mouse.addPointer(location: tester.getCenter(board()));
    addTearDown(mouse.removePointer);
    await tester.pump();
  }

  Future<void> typeSlashWhiteboard(WidgetTester tester) async {
    await tester.tap(section(1));
    await tester.pump();
    await typeIn(tester, '/');
    await typeIn(tester, 'wh');
  }

  Future<void> draw(
    WidgetTester tester,
    List<Offset> path, {
    Duration hold = Duration.zero,
  }) async {
    final gesture = await tester.startGesture(
      screen(tester, path.first),
      kind: PointerDeviceKind.mouse,
    );
    for (final at in path.skip(1)) {
      await gesture.moveTo(screen(tester, at));
      await tester.pump(const Duration(milliseconds: 16));
    }
    if (hold > Duration.zero) await tester.pump(hold);
    await gesture.up();
    await tester.pumpAndSettle();
  }

  testWidgets(
    'the slash command adds a focused Whiteboard in the line\'s place',
    (tester) async {
      await kit.show(tester, [
        const TextPart('How we get around:'),
        const TextPart(''),
        const TextPart('Book the train ahead.'),
      ]);
      await typeSlashWhiteboard(tester);
      expect(find.byKey(const ValueKey('choice Whiteboard')), findsOneWidget);
      await key(tester, LogicalKeyboardKey.enter);
      expect(kinds(), [
        BridgeBlockKind.section,
        BridgeBlockKind.whiteboard,
        BridgeBlockKind.section,
      ]);
      expect(find.byKey(const Key('whiteboard tools')), findsOneWidget);
      expect(boardTools.tool, BoardTool.pen);
    },
  );

  testWidgets('a first click only focuses; the pen then draws a stroke', (
    tester,
  ) async {
    await kit.show(tester, [const WhiteboardPart()]);
    expect(find.byKey(const Key('whiteboard tools')), findsNothing);
    await focus(tester);
    expect(kit.applied(BridgeMutationKind.editDrawing), isEmpty);
    expect(find.byKey(const Key('whiteboard tools')), findsOneWidget);

    await draw(tester, [
      for (var x = 100.0; x <= 200; x += 10) Offset(x, 100 + (x % 20)),
    ]);
    final [added] = lastEdit().add;
    expect(added.kind, BridgeElementKind.stroke);
    expect(added.pen, BridgePen.fountain);
    expect(added.color, InkName.data3);
    final points = unpackPoints(added.points);
    expect(points.first.offset, const Offset(100, 100));
    expect(points.length, 11);
    expect(added.x, 100);
    expect(added.w, 100);
  });

  testWidgets('the highlighter marks beneath, straight along a line', (
    tester,
  ) async {
    await showFocused(tester);
    await key(tester, LogicalKeyboardKey.keyM);
    await draw(tester, [
      for (var x = 100.0; x <= 300; x += 10) Offset(x, 150 + (x % 20) / 10),
    ]);
    final [mark] = lastEdit().add;
    expect(mark.pen, BridgePen.highlighter);
    expect(mark.color, InkName.yellow);
    expect(unpackPoints(mark.points), hasLength(2), reason: 'straightened');
  });

  testWidgets('the eraser can take only the highlighter\'s marks', (
    tester,
  ) async {
    await showFocused(tester, [
      stroke(across(100)),
      stroke(across(100), color: InkName.yellow, pen: BridgePen.highlighter),
    ]);
    await key(tester, LogicalKeyboardKey.keyE);
    boardTools
      ..wholeEraser = true
      ..highlighterOnly = true;
    await draw(tester, [const Offset(200, 80), const Offset(200, 120)]);
    expect(lastEdit().remove, ['element 1']);
  });

  testWidgets('drawing and holding still snaps the stroke into a shape', (
    tester,
  ) async {
    await showFocused(tester);
    await draw(
      tester,
      across(150, step: 10),
      hold: const Duration(milliseconds: 600),
    );
    final [added] = lastEdit().add;
    expect(added.kind, BridgeElementKind.shape);
    expect(added.shape, BridgeShape.line);
    expect((added.w, added.h), (200.0, 0.0));
  });

  testWidgets('with a mouse the shape tool drags out shapes and arrows', (
    tester,
  ) async {
    await showFocused(tester);
    await key(tester, LogicalKeyboardKey.keyR);
    await draw(tester, [const Offset(40, 60), const Offset(190, 130)]);
    await key(tester, LogicalKeyboardKey.keyA);
    await draw(tester, [const Offset(200, 100), const Offset(400, 190)]);
    final [rectangle, arrow] = stored();
    expect(rectangle.shape, BridgeShape.rectangle);
    expect(frameOf(rectangle), const Rect.fromLTWH(40, 60, 150, 70));
    expect(arrow.shape, BridgeShape.line);
    expect(arrow.arrowhead, isTrue);
  });

  testWidgets('the eraser cuts a stroke where it passes, or takes it whole', (
    tester,
  ) async {
    await showFocused(tester, [stroke(across(100)), stroke(across(200))]);
    await key(tester, LogicalKeyboardKey.keyE);
    await draw(tester, [const Offset(200, 80), const Offset(200, 120)]);
    final cut = lastEdit();
    expect(cut.remove, ['element 0']);
    expect(cut.add, hasLength(2), reason: 'the two pieces either side');
    for (final piece in cut.add) {
      final points = unpackPoints(piece.points);
      expect(
        points.every((point) => (point.x - 200).abs() > 10),
        isTrue,
        reason: 'nothing left under the eraser',
      );
    }

    boardTools.wholeEraser = true;
    await draw(tester, [const Offset(150, 190), const Offset(150, 210)]);
    expect(lastEdit().remove, ['element 1']);
    expect(lastEdit().add, isEmpty);
  });

  testWidgets('the pieces of a cut stroke replace it in the stacking order', (
    tester,
  ) async {
    await showFocused(tester, [stroke(across(100)), stroke(across(200))]);
    await key(tester, LogicalKeyboardKey.keyE);
    await draw(tester, [const Offset(200, 80), const Offset(200, 120)]);
    final cut = lastEdit();
    expect(cut.add, hasLength(2));
    expect(cut.add.map((piece) => piece.replaces), everyElement('element 0'));
  });

  testWidgets('the eraser cuts a shape where it passes, and keeps the rest', (
    tester,
  ) async {
    BridgeElement shape(Rect frame, BridgeShape kind) => newElement(
      BridgeElementKind.shape,
      frame: frame,
      color: InkName.data1,
      width: 1,
      shape: kind,
    );
    await showFocused(tester, [
      shape(const Rect.fromLTWH(20, 20, 120, 60), BridgeShape.rectangle),
      shape(const Rect.fromLTWH(200, 20, 120, 60), BridgeShape.ellipse),
      shape(const Rect.fromLTWH(380, 50, 120, 0), BridgeShape.line),
    ]);
    await key(tester, LogicalKeyboardKey.keyE);
    for (final (left, edge, rest) in [
      (20.0, const Offset(80, 20), const Offset(20, 50)),
      (200.0, const Offset(260, 20), const Offset(200, 50)),
      (380.0, const Offset(440, 50), const Offset(400, 50)),
    ]) {
      final id = stored().firstWhere((e) => frameOf(e).left == left).id;
      await draw(tester, [edge.translate(0, -20), edge.translate(0, 20)]);
      final cut = lastEdit();
      expect(cut.remove, [id], reason: 'shape at $left');
      final points = [
        for (final piece in cut.add) ...unpackPoints(piece.points),
      ];
      expect(
        points.every((point) => (point.offset - edge).distance > 10),
        isTrue,
        reason: 'shape at $left: nothing left under the eraser',
      );
      expect(
        points.any((point) => (point.offset - rest).distance < 6),
        isTrue,
        reason: 'shape at $left: the rest of its outline stays',
      );
    }
  });

  testWidgets('a board read during an eraser drag brings nothing back', (
    tester,
  ) async {
    await showFocused(tester, [stroke(across(100))]);
    await key(tester, LogicalKeyboardKey.keyE);
    final gesture = await tester.startGesture(
      screen(tester, const Offset(150, 80)),
      kind: PointerDeviceKind.mouse,
    );
    await gesture.moveTo(screen(tester, const Offset(150, 120)));
    await tester.pump();
    await kit.boardOf(tester).read();
    await tester.pump();
    await gesture.moveTo(screen(tester, const Offset(150, 60)));
    await gesture.moveTo(screen(tester, const Offset(250, 60)));
    await gesture.moveTo(screen(tester, const Offset(250, 120)));
    await gesture.up();
    await tester.pumpAndSettle();
    final edit = lastEdit();
    expect(edit.remove, ['element 0']);
    expect(edit.add, hasLength(3), reason: 'three pieces, none twice');
  });

  testWidgets('erasing part of a resized stroke keeps its pieces\' size', (
    tester,
  ) async {
    await showFocused(tester, [
      stroke(across(100), frame: const Rect.fromLTWH(100, 100, 400, 0)),
    ]);
    await key(tester, LogicalKeyboardKey.keyE);
    await draw(tester, [const Offset(300, 80), const Offset(300, 120)]);
    expect(lastEdit().add, hasLength(2));
    for (final piece in lastEdit().add) {
      final bounds = pointsBounds(unpackPoints(piece.points));
      expect(piece.w / bounds.width, closeTo(2, 0.01), reason: 'still twice');
    }
  });

  testWidgets(
    'the lasso selects what it encloses; a drag moves it, ⌫ deletes',
    (tester) async {
      await showFocused(tester, [
        box(const Rect.fromLTWH(100, 100, 80, 50), InkName.data1),
        box(const Rect.fromLTWH(400, 100, 80, 50), InkName.data2),
      ]);
      await key(tester, LogicalKeyboardKey.keyV);
      await draw(tester, [
        const Offset(80, 80),
        const Offset(220, 80),
        const Offset(220, 180),
        const Offset(80, 180),
        const Offset(80, 85),
      ]);
      expect(find.byKey(const Key('whiteboard delete')), findsOneWidget);
      await draw(tester, [const Offset(140, 125), const Offset(160, 145)]);
      final [moved] = lastEdit().change;
      expect(moved.id, 'element 0');
      expect((moved.x, moved.y), (120.0, 120.0));

      await key(tester, LogicalKeyboardKey.backspace);
      expect(lastEdit().remove, ['element 0']);
      expect([for (final element in stored()) element.id], ['element 1']);
    },
  );

  testWidgets('the text tool places a text box', (tester) async {
    await showFocused(tester);
    await key(tester, LogicalKeyboardKey.keyT);
    await clickAt(tester, const Offset(120, 120));
    await tester.enterText(find.byKey(const Key('whiteboard text')), 'Lisbon');
    await tap(tester, find.byKey(const Key('whiteboard text')));
    expect(find.byKey(const Key('whiteboard text')), findsOneWidget);
    expect(kit.applied(BridgeMutationKind.editDrawing), isEmpty);
    await clickAt(tester, const Offset(500, 300));
    final [text] = lastEdit().add;
    expect(text.kind, BridgeElementKind.text);
    expect(text.text, 'Lisbon');
    expect(text.x, 120);
  });

  testWidgets('text still being typed is kept when its Page is left', (
    tester,
  ) async {
    await showFocused(tester);
    await key(tester, LogicalKeyboardKey.keyT);
    await clickAt(tester, const Offset(120, 120));
    await tester.enterText(find.byKey(const Key('whiteboard text')), 'Lisbon');
    kit.workspace.open.value = null;
    await tester.pumpAndSettle();
    expect(lastEdit().add.single.text, 'Lisbon');
  });

  testWidgets(
    'full screen shows the same board until Done, and closes once its Whiteboard is gone',
    (tester) async {
      await kit.show(tester, [
        WhiteboardPart([
          stroke(const [Offset(10, 10), Offset(60, 40)]),
        ]),
      ]);
      await hover(tester);
      await tap(tester, find.byKey(const Key('whiteboard full screen')));
      expect(find.byKey(const Key('whiteboard full')), findsOneWidget);
      expect(find.byKey(const Key('whiteboard tools')), findsOneWidget);
      await tap(tester, find.byKey(const Key('whiteboard done')));
      expect(find.byKey(const Key('whiteboard full')), findsNothing);
      expect(board(), findsOneWidget);

      final shown = kit.boardOf(tester);
      await tap(tester, find.byKey(const Key('whiteboard full screen')));
      kit.fake.whiteboards.clear();
      await shown.read();
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('whiteboard full')), findsNothing);
    },
  );

  testWidgets('strokes still on their way draw apart and select nothing', (
    tester,
  ) async {
    await showFocused(tester);
    kit.fake.gate = Completer<void>();
    await draw(tester, [const Offset(100, 100), const Offset(200, 100)]);
    await draw(tester, [const Offset(100, 200), const Offset(100, 300)]);
    final board = kit.boardOf(tester);
    final pending = board.elements;
    expect(pending, hasLength(2));
    expect(
      board.cache.points(pending[0]).first.offset,
      isNot(board.cache.points(pending[1]).first.offset),
    );
    await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyA);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
    await tester.pump();
    expect(tester.takeException(), isNull);
    expect(board.selected, isEmpty, reason: 'only stored elements select');
    kit.fake.gate!.complete();
    await tester.pumpAndSettle();
    expect(stored(), hasLength(2));
  });

  testWidgets('a tool change mid-drag keeps the move it had shown', (
    tester,
  ) async {
    await showFocused(tester, [
      box(const Rect.fromLTWH(100, 100, 80, 50), InkName.data1),
    ]);
    await key(tester, LogicalKeyboardKey.keyV);
    await draw(tester, [
      const Offset(80, 80),
      const Offset(220, 80),
      const Offset(220, 180),
      const Offset(80, 180),
      const Offset(80, 85),
    ]);
    final gesture = await tester.startGesture(
      screen(tester, const Offset(140, 125)),
      kind: PointerDeviceKind.mouse,
    );
    addTearDown(gesture.removePointer);
    await gesture.moveTo(screen(tester, const Offset(140, 135)));
    await key(tester, LogicalKeyboardKey.keyP);
    await gesture.moveTo(screen(tester, const Offset(140, 150)));
    await gesture.up();
    await tester.pumpAndSettle();
    expect(frameOf(stored().single).top, 110);
  });

  testWidgets('a horizontal line grabs by its middle, so a drag moves it', (
    tester,
  ) async {
    await showFocused(tester, [
      newElement(
        BridgeElementKind.shape,
        frame: const Rect.fromLTWH(100, 100, 200, 0),
        color: InkName.data1,
        width: 1,
        shape: BridgeShape.line,
      ),
    ]);
    await key(tester, LogicalKeyboardKey.keyV);
    await draw(tester, [
      const Offset(80, 80),
      const Offset(320, 80),
      const Offset(320, 120),
      const Offset(80, 120),
      const Offset(80, 85),
    ]);
    await draw(tester, [const Offset(200, 100), const Offset(200, 140)]);
    expect(frameOf(stored().single).top, 140);
  });

  testWidgets(
    'a highlighter\'s whole band erases, not only its pen-size core',
    (tester) async {
      await showFocused(tester, [
        copyElement(
          stroke(
            across(100),
            color: InkName.yellow,
            pen: BridgePen.highlighter,
          ),
          width: 2,
        ),
      ]);
      await key(tester, LogicalKeyboardKey.keyE);
      boardTools.wholeEraser = true;
      await draw(tester, [const Offset(200, 120), const Offset(200, 121)]);
      expect(lastEdit().remove, ['element 0']);
    },
  );

  testWidgets('a partial erase cuts a stretched stroke where the circle is', (
    tester,
  ) async {
    await showFocused(tester, [
      stroke(across(100), frame: const Rect.fromLTWH(100, 100, 100, 0)),
    ]);
    await key(tester, LogicalKeyboardKey.keyE);
    await draw(tester, [const Offset(208, 100), const Offset(208, 101)]);
    final piece = lastEdit().add.single;
    expect(piece.x + piece.w, lessThan(197), reason: 'cut 12 board px short');
  });

  testWidgets('dragging a bound arrow by itself unbinds it', (tester) async {
    await showFocused(tester, [
      box(const Rect.fromLTWH(100, 100, 200, 100), InkName.data1),
      copyElement(
        newElement(
          BridgeElementKind.shape,
          frame: const Rect.fromLTWH(100, 150, 150, 150),
          color: InkName.data1,
          width: 1,
          shape: BridgeShape.line,
          arrowhead: true,
        ),
        binding: const BridgeBinding(
          start: BridgeAnchor(element: 'element 0', x: -1, y: 0),
        ),
      ),
    ]);
    await key(tester, LogicalKeyboardKey.keyV);
    await clickAt(tester, const Offset(175, 225));
    await draw(tester, [const Offset(175, 225), const Offset(195, 225)]);
    final arrow = lastEdit().change.singleWhere(
      (change) => change.id == 'element 1',
    );
    expect(arrow.binding.start, isNull);
    expect(arrow.binding.end, isNull);
    expect(arrow.x, 120);
  });

  testWidgets(
    'a typed text box leaves the board focused for the toolbar, and a click selects it',
    (tester) async {
      await showFocused(tester);
      await key(tester, LogicalKeyboardKey.keyT);
      await clickAt(tester, const Offset(120, 120));
      await tester.enterText(
        find.byKey(const Key('whiteboard text')),
        'Lisbon',
      );
      await tap(tester, find.byKey(const ValueKey('tool lasso')));
      expect(find.byKey(const Key('whiteboard tools')), findsOneWidget);
      await clickAt(tester, const Offset(150, 125));
      expect(kit.boardOf(tester).selected, equals({stored().single.id}));
      await tester.tapAt(const Offset(5, 5));
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('whiteboard tools')), findsNothing);
    },
  );

  testWidgets('an arrow that starts on a shape\'s edge binds to that shape', (
    tester,
  ) async {
    await showFocused(tester, [
      box(const Rect.fromLTWH(100, 100, 200, 100), InkName.data1),
    ]);
    await key(tester, LogicalKeyboardKey.keyA);
    await draw(tester, [const Offset(103, 150), const Offset(250, 300)]);
    final arrow = lastEdit().add.single;
    expect(arrow.binding.start?.element, 'element 0');
    expect((arrow.x, arrow.y), (100.0, 150.0), reason: 'on the edge');
    expect(arrow.binding.end, isNull);
  });

  testWidgets('moving a shape moves the bound arrow and text', (tester) async {
    await showFocused(tester, [
      box(const Rect.fromLTWH(100, 100, 200, 100), InkName.data1),
      copyElement(
        newElement(
          BridgeElementKind.shape,
          frame: const Rect.fromLTWH(100, 150, 150, 150),
          color: InkName.data1,
          width: 1,
          shape: BridgeShape.line,
          arrowhead: true,
        ),
        binding: const BridgeBinding(
          start: BridgeAnchor(element: 'element 0', x: -1, y: 0),
        ),
      ),
    ]);
    await key(tester, LogicalKeyboardKey.keyV);
    await clickAt(tester, const Offset(200, 120));
    await draw(tester, [const Offset(200, 120), const Offset(200, 170)]);
    final moved = {for (final change in lastEdit().change) change.id: change};
    expect(
      moved['element 1']?.y,
      200,
      reason: 'the arrow end follows its edge',
    );
    expect(moved['element 1']?.x, 100);
  });

  testWidgets(
    'a text typed inside a rectangle is centred in it and moves with it',
    (tester) async {
      await showFocused(tester, [
        box(const Rect.fromLTWH(100, 100, 200, 100), InkName.data1),
      ]);
      await key(tester, LogicalKeyboardKey.keyT);
      await clickAt(tester, const Offset(150, 130));
      await tester.enterText(
        find.byKey(const Key('whiteboard text')),
        'Lisbon',
      );
      await key(tester, LogicalKeyboardKey.escape);
      final text = stored().singleWhere(
        (element) => element.kind == BridgeElementKind.text,
      );
      expect(text.binding.centredIn, 'element 0');
      expect(frameOf(text).center.dx, closeTo(200, 0.01));
      expect(frameOf(text).center.dy, closeTo(150, 0.01));

      await key(tester, LogicalKeyboardKey.keyV);
      await clickAt(tester, const Offset(150, 110));
      await draw(tester, [const Offset(150, 110), const Offset(150, 160)]);
      final moved = {for (final change in lastEdit().change) change.id: change};
      expect(moved[text.id]!.y - text.y, closeTo(50, 0.01));
    },
  );

  testWidgets(
    'a text box is selected by click, dragged and resized by its corner',
    (tester) async {
      await showFocused(tester, [
        newElement(
          BridgeElementKind.text,
          frame: const Rect.fromLTWH(100, 100, 240, 30),
          color: InkName.text,
          width: 1,
          text: 'Lisbon',
        ),
      ]);
      await key(tester, LogicalKeyboardKey.keyV);
      await clickAt(tester, const Offset(150, 110));
      expect(kit.boardOf(tester).selected, hasLength(1));
      await draw(tester, [const Offset(150, 110), const Offset(170, 130)]);
      expect(frameOf(stored().single).topLeft, const Offset(120, 120));
      final corner = selectionBox(kit.boardOf(tester))!.$1[2];
      await draw(tester, [corner, corner + const Offset(60, 20)]);
      expect(stored().single.w, 300);
    },
  );

  testWidgets('a text box is laid out at its own width at any zoom', (
    tester,
  ) async {
    await showFocused(tester);
    kit.boardOf(tester).zoomBy(2, Offset.zero);
    await tester.pumpAndSettle();
    await key(tester, LogicalKeyboardKey.keyT);
    await clickAt(tester, const Offset(120, 120));
    expect(tester.getSize(find.byKey(const Key('whiteboard text'))).width, 240);
  });

  testWidgets('a text box\'s frame grows with its size', (tester) async {
    await showFocused(tester, [
      newElement(
        BridgeElementKind.text,
        frame: const Rect.fromLTWH(100, 100, 240, 30),
        color: InkName.text,
        width: 0,
        text: 'Lisbon',
      ),
    ]);
    await key(tester, LogicalKeyboardKey.keyV);
    await draw(tester, [
      const Offset(80, 80),
      const Offset(400, 80),
      const Offset(400, 160),
      const Offset(80, 160),
      const Offset(80, 85),
    ]);
    await tap(tester, textSize('L'));
    expect(stored().single.h, greaterThanOrEqualTo(28 * 1.25));
  });

  testWidgets('leaving full screen mid-drag releases the board for reads', (
    tester,
  ) async {
    await kit.show(tester, [const WhiteboardPart()]);
    await hover(tester);
    await tap(tester, find.byKey(const Key('whiteboard full screen')));
    final canvas = find.descendant(
      of: find.byKey(const Key('whiteboard full')),
      matching: find.byKey(const Key('whiteboard canvas')),
    );
    final origin = tester.getTopLeft(canvas);
    final gesture = await tester.startGesture(
      origin + const Offset(120, 120),
      kind: PointerDeviceKind.mouse,
    );
    addTearDown(gesture.removePointer);
    await gesture.moveTo(origin + const Offset(160, 120));
    await tap(tester, find.byKey(const Key('whiteboard done')));
    final id = kit.fake.whiteboards.keys.single;
    final drawing = kit.fake.whiteboards[id]!;
    kit.fake.whiteboards[id] = BridgeDrawing(
      style: drawing.style,
      elements: [
        ...drawing.elements,
        copyElement(stroke(across(200)), id: 'added'),
      ],
    );
    final shown = kit.boardOf(tester);
    await shown.read();
    await tester.pumpAndSettle();
    expect([
      for (final element in shown.elements) element.id,
    ], contains('added'));
  });

  testWidgets('single letters pick the tools, and R, O, L and A pick a shape', (
    tester,
  ) async {
    await showFocused(tester);
    for (final (letter, tool) in [
      (LogicalKeyboardKey.keyV, BoardTool.lasso),
      (LogicalKeyboardKey.keyP, BoardTool.pen),
      (LogicalKeyboardKey.keyM, BoardTool.highlighter),
      (LogicalKeyboardKey.keyE, BoardTool.eraser),
      (LogicalKeyboardKey.keyS, BoardTool.shape),
      (LogicalKeyboardKey.keyT, BoardTool.text),
      (LogicalKeyboardKey.keyN, BoardTool.note),
      (LogicalKeyboardKey.keyH, BoardTool.hand),
    ]) {
      await key(tester, letter);
      expect(boardTools.tool, tool, reason: letter.keyLabel);
    }
    for (final (letter, kind) in [
      (LogicalKeyboardKey.keyR, ShapeKind.rectangle),
      (LogicalKeyboardKey.keyO, ShapeKind.ellipse),
      (LogicalKeyboardKey.keyL, ShapeKind.line),
      (LogicalKeyboardKey.keyA, ShapeKind.arrow),
    ]) {
      await key(tester, letter);
      expect((boardTools.tool, boardTools.shape), (BoardTool.shape, kind));
    }
  });

  testWidgets('a letter typed into a text box picks no tool', (tester) async {
    await showFocused(tester);
    await key(tester, LogicalKeyboardKey.keyT);
    await clickAt(tester, const Offset(120, 120));
    await key(tester, LogicalKeyboardKey.keyV);
    expect(boardTools.tool, BoardTool.text);
  });

  testWidgets('the hand drags the board, and Space-drag pans with any tool', (
    tester,
  ) async {
    await showFocused(tester);
    final board = kit.boardOf(tester);
    final before = board.origin;
    await key(tester, LogicalKeyboardKey.keyH);
    await draw(tester, [const Offset(200, 200), const Offset(260, 240)]);
    expect(board.origin, before - const Offset(60, 40));
    await key(tester, LogicalKeyboardKey.keyP);
    await tester.sendKeyDownEvent(LogicalKeyboardKey.space);
    await draw(tester, [const Offset(200, 200), const Offset(180, 210)]);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.space);
    expect(board.origin, before - const Offset(40, 50));
    expect(kit.applied(BridgeMutationKind.editDrawing), isEmpty);
  });

  testWidgets('a Space released after focus left the board does not leave '
      'the next drag panning', (tester) async {
    await showFocused(tester);
    await tester.sendKeyDownEvent(LogicalKeyboardKey.space);
    FocusManager.instance.primaryFocus?.unfocus();
    await tester.pumpAndSettle();
    await tester.sendKeyUpEvent(LogicalKeyboardKey.space);
    await focus(tester);
    await draw(tester, across(120));
    expect(kit.applied(BridgeMutationKind.editDrawing), isNotEmpty);
  });

  testWidgets(
    'clicking the pen again opens its variants; a choice closes them and shows in the icon',
    (tester) async {
      await showFocused(tester);
      expect(find.text('Ball'), findsNothing);
      expect(iconOf(tester, 'tool pen'), LucideIcons.pen);
      await tap(tester, find.byKey(const ValueKey('tool pen')));
      expect(find.byKey(const Key('pen variants')), findsOneWidget);
      expect(
        find.text('Hold at the end of a stroke to snap a shape'),
        findsOneWidget,
      );
      await tap(tester, find.byKey(const ValueKey('variant brush')));
      expect(boardTools.pen, BridgePen.brush);
      expect(find.byKey(const Key('pen variants')), findsNothing);
      expect(iconOf(tester, 'tool pen'), LucideIcons.brush);
    },
  );

  testWidgets('the eraser offers Partial and Whole; another tool closes them', (
    tester,
  ) async {
    await showFocused(tester);
    await key(tester, LogicalKeyboardKey.keyE);
    await tap(tester, find.byKey(const ValueKey('tool eraser')));
    expect(find.byKey(const Key('eraser variants')), findsOneWidget);
    await tap(tester, find.byKey(const ValueKey('variant whole')));
    expect(boardTools.wholeEraser, isTrue);
    expect(iconOf(tester, 'tool eraser'), LucideIcons.trash);
    await tap(tester, find.byKey(const ValueKey('tool eraser')));
    await tap(tester, find.byKey(const ValueKey('tool lasso')));
    expect(boardTools.tool, BoardTool.lasso);
    expect(find.byKey(const Key('eraser variants')), findsNothing);
  });

  testWidgets(
    'with a mouse, tools show their key letter; on touch they show none',
    (tester) async {
      await showFocused(tester);
      expect(find.text('V'), findsNothing);
      await hover(tester);
      expect(find.text('V'), findsOneWidget);
      expect(find.byTooltip('Lasso (V)'), findsOneWidget);
      expect(find.byTooltip('Hand (H)'), findsOneWidget);
    },
  );

  testWidgets(
    'a custom color from the hex field inks strokes and stays as the fifth swatch',
    (tester) async {
      await showFocused(tester);
      final handle = tester.ensureSemantics();
      expect(
        tester
            .getSemantics(find.byKey(const ValueKey('color data-3')))
            .flagsCollection
            .isSelected,
        Tristate.isTrue,
      );
      handle.dispose();
      await tap(tester, find.byKey(const ValueKey('custom color')));
      expect(find.byKey(const Key('custom colors')), findsOneWidget);
      await tester.enterText(find.byKey(const Key('custom hex')), '#123456');
      await tester.testTextInput.receiveAction(TextInputAction.done);
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('custom colors')), findsNothing);
      expect(boardTools.customInks[BoardTool.pen], '#123456');
      expect(find.byKey(const ValueKey('custom ink')), findsOneWidget);
      await draw(tester, across(120));
      expect([for (final element in stored()) element.color], ['#123456']);

      await tap(tester, find.byKey(const ValueKey('custom color')));
      await tap(tester, find.byKey(const ValueKey('grid #e03131')));
      expect(boardTools.customInks[BoardTool.pen], '#e03131');
      expect(find.byKey(const ValueKey('custom ink')), findsOneWidget);
    },
  );

  testWidgets('esc closes the custom color panel and keeps the tool', (
    tester,
  ) async {
    await showFocused(tester);
    await tap(tester, find.byKey(const ValueKey('custom color')));
    await tap(tester, find.byKey(const Key('custom hex')));
    expectOne(find.byKey(const Key('custom colors')));
    await key(tester, LogicalKeyboardKey.escape);
    expectNone(find.byKey(const Key('custom colors')));
    expect(boardTools.tool, BoardTool.pen);
  });

  testWidgets('a typed letter in the hex field picks no tool', (tester) async {
    await showFocused(tester);
    await tap(tester, find.byKey(const ValueKey('custom color')));
    await tester.enterText(find.byKey(const Key('custom hex')), '');
    await key(tester, LogicalKeyboardKey.keyA);
    expect(boardTools.tool, BoardTool.pen);
  });

  testWidgets('a key typed in the hex field is left to text input', (
    tester,
  ) async {
    await showFocused(tester);
    await tap(tester, find.byKey(const ValueKey('custom color')));
    await tap(tester, find.byKey(const Key('custom hex')));
    expect(await tester.sendKeyEvent(LogicalKeyboardKey.keyA), isFalse);
    await tester.pumpAndSettle();
    expect(boardTools.tool, BoardTool.pen);
  });

  testWidgets('⌫ in the hex field deletes a digit', (tester) async {
    await showFocused(tester);
    await tap(tester, find.byKey(const ValueKey('custom color')));
    final hex = find.byKey(const Key('custom hex'));
    await tester.enterText(hex, '#12345');
    await key(tester, LogicalKeyboardKey.backspace);
    expect(tester.widget<TextField>(hex).controller!.text, '#1234');
  });

  testWidgets('the pen width is picked from S, M and L', (tester) async {
    await showFocused(tester);
    await tap(tester, find.text('L'));
    expect(boardTools.widthOf(BoardTool.pen), 2);
    await tap(tester, find.text('S'));
    expect(boardTools.widthOf(BoardTool.pen), 0);
  });

  testWidgets(
    'S, M, L and XL set the size of new text and of the selected text',
    (tester) async {
      await showFocused(tester);
      await key(tester, LogicalKeyboardKey.keyT);
      await tap(tester, textSize('XL'));
      expect(boardTools.widthOf(BoardTool.text), 3);
      await clickAt(tester, const Offset(120, 120));
      await tester.enterText(
        find.byKey(const Key('whiteboard text')),
        'Lisbon',
      );
      await clickAt(tester, const Offset(500, 300));
      expect(lastEdit().add.single.width, 3);

      await key(tester, LogicalKeyboardKey.keyV);
      await draw(tester, const [
        Offset(100, 90),
        Offset(380, 90),
        Offset(380, 160),
        Offset(100, 160),
        Offset(100, 95),
      ]);
      await tap(tester, textSize('S'));
      expect(lastEdit().change.single.width, 0);
    },
  );

  testWidgets('the sticky note tool places a note where it is clicked', (
    tester,
  ) async {
    await showFocused(tester);
    await key(tester, LogicalKeyboardKey.keyN);
    await tap(tester, find.byKey(const ValueKey('color pink')));
    await clickAt(tester, const Offset(120, 120));
    await tester.enterText(find.byKey(const Key('whiteboard text')), 'Lisbon');
    await clickAt(tester, const Offset(500, 300));
    final [note] = lastEdit().add;
    expect(note.kind, BridgeElementKind.note);
    expect((note.x, note.y, note.w, note.h), (120.0, 120.0, 160.0, 160.0));
    expect(note.color, InkName.pink);
    expect(note.text, 'Lisbon');
  });

  testWidgets('a double click on a sticky note edits its text', (tester) async {
    await showFocused(tester, [
      newElement(
        BridgeElementKind.note,
        frame: const Rect.fromLTWH(100, 100, 160, 160),
        color: InkName.blue,
        width: 1,
        text: 'Lisbon',
      ),
    ]);
    await key(tester, LogicalKeyboardKey.keyV);
    await clickAt(tester, const Offset(150, 150));
    expect(find.byKey(const Key('whiteboard text')), findsNothing);
    await clickAt(tester, const Offset(150, 150));
    await tester.enterText(find.byKey(const Key('whiteboard text')), 'Porto');
    await clickAt(tester, const Offset(500, 300));
    final changed = lastEdit().change.single;
    expect(changed.text, 'Porto');
    expect(changed.color, InkName.blue, reason: 'its colour stays');
    expect((changed.x, changed.w), (100.0, 160.0));
  });

  testWidgets('a selected sticky note takes another of the five colours', (
    tester,
  ) async {
    await showFocused(tester, [
      newElement(
        BridgeElementKind.note,
        frame: const Rect.fromLTWH(100, 100, 160, 160),
        color: InkName.yellow,
        width: 1,
      ),
    ]);
    await key(tester, LogicalKeyboardKey.keyV);
    await draw(tester, [
      const Offset(60, 60),
      const Offset(300, 60),
      const Offset(300, 300),
      const Offset(60, 300),
      const Offset(60, 64),
    ]);
    await tap(tester, find.byKey(const ValueKey('color purple')));
    expect(lastEdit().change.single.color, InkName.purple);
  });

  testWidgets('a picture pasted while the Whiteboard is focused goes onto it', (
    tester,
  ) async {
    await showFocused(tester);
    readClipboard = () async => Pasted(image: picturePng);
    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    await mouse.addPointer(location: Offset.zero);
    addTearDown(mouse.removePointer);
    await mouse.moveTo(screen(tester, const Offset(120, 120)));
    await tester.pump();
    await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
    await key(tester, LogicalKeyboardKey.keyV);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
    await decoded(tester);

    final [picture] = lastEdit().add;
    expect(picture.kind, BridgeElementKind.image);
    expect((picture.x, picture.y), (120.0, 120.0), reason: 'at the pointer');
    expect(picture.media?.name, 'Pasted image.png');
    expect((picture.w, picture.h), (4.0, 2.0), reason: 'its own size');
    expect(kinds(), [BridgeBlockKind.whiteboard]);
    readClipboard = () async => const Pasted();
  });

  testWidgets(
    'a picture dropped on the Whiteboard lands there, and other files go after it',
    (tester) async {
      MediaPlatform.fileSize = (path) async => kit.fake.files[path]!.length;
      await kit.show(tester, [
        const TextPart('The trip:'),
        const WhiteboardPart(),
        const TextPart('After'),
      ]);
      kit.fake.files['/Users/me/Dusk.png'] = picturePng;
      kit.fake.files['/Users/me/budget.pdf'] = Uint8List.fromList([1, 2, 3]);
      Future<void> native(String method, Object arguments) async {
        await tester.binding.defaultBinaryMessenger.handlePlatformMessage(
          'desktop_drop',
          const StandardMethodCodec().encodeMethodCall(
            MethodCall(method, arguments),
          ),
          (_) {},
        );
        await tester.pump();
      }

      final at = screen(tester, const Offset(200, 100));
      final paths = ['/Users/me/Dusk.png', '/Users/me/budget.pdf'];
      await native('entered', [at.dx, at.dy]);
      await native('performOperation', paths);
      await decoded(tester);

      final [picture] = lastEdit().add;
      expect(picture.kind, BridgeElementKind.image);
      expect(picture.media?.name, 'Dusk.png');
      expect((picture.x, picture.y), (200.0, 100.0));
      expect(kinds(), [
        BridgeBlockKind.section,
        BridgeBlockKind.whiteboard,
        BridgeBlockKind.media,
        BridgeBlockKind.section,
      ]);
    },
  );

  testWidgets('a picture keeps its aspect ratio when a corner is dragged', (
    tester,
  ) async {
    await showFocused(tester, [
      newElement(
        BridgeElementKind.image,
        frame: const Rect.fromLTWH(100, 100, 200, 100),
        color: InkName.text,
        width: 1,
        media: BridgeMedia(
          name: 'Dusk.png',
          mediaType: 'image/png',
          attachment: 'a',
          size: 81,
        ),
      ),
    ]);
    await key(tester, LogicalKeyboardKey.keyV);
    await clickAt(tester, const Offset(150, 150));
    await draw(tester, [const Offset(300, 200), const Offset(450, 260)]);
    await decoded(tester);
    final changed = lastEdit().change.single;
    expect((changed.w, changed.h), (350.0, 175.0));
  });

  List<Offset> loopAround(Offset centre, double radius) => [
    for (var step = 0; step <= 40; step++)
      centre + Offset.fromDirection(math.pi * 2 * step / 40, radius),
  ];

  testWidgets(
    'a closed loop drawn with the pen, then tapped inside within a second, selects what it encloses',
    (tester) async {
      await showFocused(tester, [
        box(const Rect.fromLTWH(160, 120, 80, 60), InkName.data1),
        box(const Rect.fromLTWH(400, 120, 60, 60), InkName.data1),
      ]);
      await draw(tester, loopAround(const Offset(200, 150), 120));
      await clickAt(tester, const Offset(200, 150));
      expect(kit.boardOf(tester).selected, {'element 0'});
      expect(
        kit.applied(BridgeMutationKind.editDrawing),
        isEmpty,
        reason: 'the loop is gone',
      );
    },
  );

  testWidgets('a closed loop left alone for a second stays a pen stroke', (
    tester,
  ) async {
    await showFocused(tester);
    await draw(tester, loopAround(const Offset(200, 150), 120));
    await tester.pump(const Duration(seconds: 2));
    final [added] = lastEdit().add;
    expect(added.kind, BridgeElementKind.stroke);
    expect(added.pen, BridgePen.fountain);
  });

  testWidgets('a tap outside a loop keeps the loop as a stroke', (
    tester,
  ) async {
    await showFocused(tester, [
      box(const Rect.fromLTWH(160, 120, 80, 60), InkName.data1),
    ]);
    await draw(tester, loopAround(const Offset(200, 150), 120));
    await clickAt(tester, const Offset(440, 80));
    expect(lastEdit().add.single.kind, BridgeElementKind.stroke);
    expect(kit.boardOf(tester).selected, isEmpty);
  });

  testWidgets('selected ink converts to one text box, in one step, on macOS', (
    tester,
  ) async {
    final recognized = <Uint8List>[];
    final recognize = InkPlatform.recognize;
    InkPlatform.recognize = (png) async {
      recognized.add(png);
      return 'Lisbon';
    };
    addTearDown(() => InkPlatform.recognize = recognize);
    await showFocused(tester, [
      stroke(across(100)),
      stroke(across(160)),
      box(const Rect.fromLTWH(400, 200, 60, 60), InkName.data1),
    ]);
    await key(tester, LogicalKeyboardKey.keyV);
    await draw(tester, [
      const Offset(60, 60),
      const Offset(340, 60),
      const Offset(340, 200),
      const Offset(60, 200),
      const Offset(60, 64),
    ]);
    await tap(tester, find.byKey(const Key('whiteboard convert to text')));
    await decoded(tester);

    expect(recognized, hasLength(1));
    expect(recognized.single.take(4), [137, 80, 78, 71], reason: 'a PNG');
    final edit = lastEdit();
    expect(edit.remove, ['element 0', 'element 1']);
    final [text] = edit.add;
    expect(text.kind, BridgeElementKind.text);
    expect(text.text, 'Lisbon');
    expect(frameOf(text).left, 100.0);
    expect(frameOf(text).right, frameOf(stroke(across(160))).right);
    expect(kit.applied(BridgeMutationKind.editDrawing), hasLength(1));
  }, skip: !Platform.isMacOS);

  testWidgets('Convert to text needs macOS, and says so where it is dimmed', (
    tester,
  ) async {
    InkPlatform.macOS = false;
    addTearDown(() => InkPlatform.macOS = true);
    await showFocused(tester, [stroke(across(100))]);
    await key(tester, LogicalKeyboardKey.keyV);
    await draw(tester, [
      const Offset(60, 60),
      const Offset(340, 60),
      const Offset(340, 200),
      const Offset(60, 200),
      const Offset(60, 64),
    ]);
    final button = tester.widget<LiquidIconButton>(
      find.byKey(const Key('whiteboard convert to text')),
    );
    expect(button.onPressed, isNull);
    expect(button.disabledReason, 'Converting ink to text needs macOS for now');
  });

  testWidgets(
    'a stylus stroke on a blank Page starts a Whiteboard that keeps it',
    (tester) async {
      await kit.show(tester, const []);
      final start = tester.getCenter(find.text('Type to write.'));
      final pen = await tester.startGesture(
        start,
        kind: PointerDeviceKind.stylus,
      );
      for (var step = 1; step <= 10; step++) {
        await pen.moveTo(start + Offset(step * 10.0, step * 3.0));
        await tester.pump(const Duration(milliseconds: 16));
      }
      await pen.up();
      await tester.pumpAndSettle();

      expect(kinds(), [BridgeBlockKind.whiteboard]);
      final [kept] = stored();
      expect(kept.kind, BridgeElementKind.stroke);
      expect(unpackPoints(kept.points), hasLength(11));
      expect((kept.w, kept.h), (100.0, 30.0));
      expect(boardTools.tool, BoardTool.pen);
    },
  );

  testWidgets('a mouse drag on a blank Page adds no Whiteboard', (
    tester,
  ) async {
    await kit.show(tester, const []);
    final start = tester.getCenter(find.text('Type to write.'));
    final drag = await tester.startGesture(
      start,
      kind: PointerDeviceKind.mouse,
    );
    for (var step = 1; step <= 10; step++) {
      await drag.moveTo(start + Offset(step * 10.0, step * 3.0));
    }
    await drag.up();
    await tester.pumpAndSettle();
    expect(kit.fake.views[kit.page] ?? const [], isEmpty);
  });

  testWidgets('⋯ › Delete removes the Whiteboard', (tester) async {
    await kit.show(tester, [
      const TextPart('Intro'),
      const WhiteboardPart(),
      const TextPart('After'),
    ]);
    await hover(tester);
    await tap(tester, find.byKey(const Key('whiteboard more')));
    await tap(tester, find.byKey(const ValueKey('whiteboard Delete')));
    expect(kinds(), [BridgeBlockKind.section, BridgeBlockKind.section]);
    expect(
      kit.fake.followed.where(
        (resource) =>
            resource.kind == BridgeResourceKind.block &&
            kit.fake.whiteboards.containsKey(resource.block),
      ),
      isEmpty,
      reason: 'the board no longer follows its Block',
    );
  });
}
