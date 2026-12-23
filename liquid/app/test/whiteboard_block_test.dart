import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/material.dart';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/drawing.dart';
import 'package:liquid/src/rust/api/media.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/whiteboard/board.dart';
import 'package:liquid/src/whiteboard/board_controller.dart';
import 'package:liquid/src/whiteboard/drawn_images.dart';
import 'package:liquid/src/whiteboard/ink_geometry.dart';
import 'package:liquid/src/whiteboard/ink_text.dart';

import 'package:liquid/src/workspace/paste.dart';
import 'package:liquid/src/workspace/whiteboard_block.dart';

import 'focus_kit.dart';
import 'core_kit.dart';

List<Offset> across(double y, {double step = 5}) => [
  for (var x = 100.0; x <= 300; x += step) Offset(x, y),
];

BridgeElement stroke(
  List<Offset> points, {
  Rect? frame,
  String color = InkName.data3,
  BridgePen pen = .ball,
}) {
  final ink = [for (final at in points) InkPoint(at.dx, at.dy)];
  return newElement(
    .stroke,
    frame: frame ?? pointsBounds(ink),
    color: color,
    width: 1,
    pen: pen,
    points: packPoints(ink),
  );
}

BridgeElement box(Rect frame, String color) =>
    newElement(.shape, frame: frame, color: color, width: 1);

Finder textSize(String label) =>
    inside(find.byKey(const Key('whiteboard text sizes')), find.text(label));

void main() {
  final kit = CoreKit();

  setUp(() {
    boardTools
      ..colors.addAll(BoardTools().colors)
      ..widths.addAll(BoardTools().widths)
      ..customInks.clear()
      ..tool = .pen
      ..pen = .fountain
      ..shape = .snap
      ..wholeEraser = false
      ..highlighterOnly = false;
  });

  Finder board() => find.byKey(const Key('whiteboard'));

  BridgeDrawing drawing() {
    final board = kit.views.singleWhere((view) => view.kind == .whiteboard);
    return kit.core.ask(.drawing, page: kit.page, block: board.block).drawing!;
  }

  List<BridgeElement> stored() => drawing().elements;

  List<BridgeBlockKind> kinds() => [for (final view in kit.views) view.kind];

  BridgeDrawingEdit lastEdit() => kit.applied(.editDrawing).last.drawing!;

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

  Future<void> decoded(WidgetTester tester, {bool Function()? until}) async {
    await tester.runAsync(() async {
      await pumpEventQueue();
      for (var wait = 0; until?.call() == false && wait < 200; wait++) {
        await Future<void>.delayed(const Duration(milliseconds: 10));
      }
    });
    await tester.pumpAndSettle();
  }

  Future<void> hover(WidgetTester tester) async {
    final mouse = await tester.createGesture(kind: .mouse);
    await mouse.addPointer(location: tester.getCenter(board()));
    addTearDown(mouse.removePointer);
    await tester.pump();
  }

  Future<void> draw(
    WidgetTester tester,
    List<Offset> path, {
    Duration hold = .zero,
  }) async {
    final gesture = await tester.startGesture(
      screen(tester, path.first),
      kind: .mouse,
    );
    for (final at in path.skip(1)) {
      await gesture.moveTo(screen(tester, at));
      await tester.pump(const Duration(milliseconds: 16));
    }
    if (hold > .zero) await tester.pump(hold);
    await gesture.up();
    await tester.pumpAndSettle();
  }

  Future<void> tapKey(WidgetTester tester, String label) =>
      tap(tester, find.byKey(Key(label)));

  testWidgets('a custom pen keeps its ink and width across tool changes', (
    tester,
  ) async {
    await showFocused(tester);
    await tapKey(tester, 'tool pen');
    await tapKey(tester, 'variant brush');
    await tapKey(tester, 'custom color');
    await tapKey(tester, 'grid #1971c2');
    await tap(
      tester,
      inside(find.byKey(const Key('whiteboard widths')), find.text('L')),
    );
    await tapKey(tester, 'tool eraser');
    await tapKey(tester, 'tool eraser');
    await tapKey(tester, 'variant whole');
    await tapKey(tester, 'tool pen');
    await draw(tester, across(145));
    final pen = lastEdit().add.single;
    expect((pen.pen, pen.width, pen.color), (BridgePen.brush, 2, '#1971c2'));
    await tapKey(tester, 'tool eraser');
    await draw(tester, [const Offset(180, 130), const Offset(180, 155)]);
    expect(stored(), isEmpty);
  });

  testWidgets(
    'select all scales and rotates a group together and edits just its ink',
    (tester) async {
      await showFocused(tester, [
        box(const .fromLTWH(100, 100, 40, 50), InkName.data1),
        box(const .fromLTWH(160, 100, 40, 50), InkName.data2),
      ]);
      await tester.sendKeyDownEvent(.metaLeft);
      await key(tester, .keyA);
      await tester.sendKeyUpEvent(.metaLeft);
      await draw(tester, [const Offset(200, 150), const Offset(300, 200)]);
      expect(stored().map(frameOf), [
        const Rect.fromLTWH(100, 100, 80, 100),
        const Rect.fromLTWH(220, 100, 80, 100),
      ]);
      await tester.sendKeyDownEvent(.shift);
      await draw(tester, [const Offset(200, 80), const Offset(266, 152)]);
      await tester.sendKeyUpEvent(.shift);
      expect(
        stored().map((e) => e.rotation),
        everyElement(closeTo(math.pi / 2, 0.001)),
      );
      await tapKey(tester, 'color ${InkName.data3}');
      expect(stored().map((e) => e.color), everyElement(InkName.data3));
      await tap(tester, find.text('Clean'));
      expect(drawing().style, BridgeDrawingStyle.clean);
      await tapKey(tester, 'whiteboard delete');
      expect(stored(), isEmpty);
    },
  );

  testWidgets(
    'pasting an image keeps its bytes and aspect ratio through a resize',
    (tester) async {
      final read = readClipboard;
      addTearDown(() => readClipboard = read);
      final image = base64Decode(
        'iVBORw0KGgoAAAANSUhEUgAAACgAAAAeCAIAAADRv8uKAAAAK0lEQVR4nO3NMQ0AAAgDsMlBNnKQhQw4mvRvputExGKxWCwWi8VisVj8N158a1NqSEcsCQAAAABJRU5ErkJggg==',
      );
      readClipboard = () async => Pasted(image: image);
      await showFocused(tester);
      final board = kit.boardOf(tester);
      unawaited(board.pasteFiles(const Offset(100, 100)));
      for (var wait = 0; stored().isEmpty && wait < 200; wait++) {
        await tester.pump();
        await tester.runAsync(
          () => Future<void>.delayed(const Duration(milliseconds: 10)),
        );
      }
      await tester.pumpAndSettle();
      final pasted = stored().single;
      expect(
        kit.core.now(
          (bridge) =>
              bridge.readAttachment(attachment: pasted.media!.attachment),
        ),
        image,
      );
      expect(frameOf(pasted), const Rect.fromLTWH(100, 100, 40, 30));
      await key(tester, .keyV);
      await clickAt(tester, const Offset(120, 115));
      await draw(tester, [const Offset(140, 130), const Offset(180, 135)]);
      expect(frameOf(stored().single), const Rect.fromLTWH(100, 100, 80, 60));
      expect(stored().single.media, pasted.media);
    },
  );

  testWidgets('pictures are held as sharp as they are shown, and only near '
      'what is in view', (tester) async {
    final photo = await tester.runAsync(() async {
      final recorder = ui.PictureRecorder();
      Canvas(recorder).drawColor(const Color(0xFF336699), .src);
      final image = await recorder.endRecording().toImage(1600, 1200);
      return image.toByteData(format: .png);
    });
    final bytesOfPhoto = photo!.buffer.asUint8List();
    final photos = <String>[];
    final elements = <BridgeElement>[];
    await kit.show(
      tester,
      [WhiteboardPart(elements)],
      before: () {
        for (var at = 0; at < 20; at++) {
          photos.add(
            kit.core.now((bridge) => bridge.addBytes(bytes: bytesOfPhoto)),
          );
          elements.add(
            newElement(
              .image,
              frame: .fromLTWH(40, 40 + at * 1000, 200, 150),
              color: InkName.text,
              width: 1,
              media: BridgeMedia(
                name: '$at.png',
                mediaType: 'image/png',
                attachment: photos[at],
                size: bytesOfPhoto.length,
              ),
            ),
          );
        }
      },
    );
    List<Object?> reads() => [
      for (final call in kit.core.called('read_attachment')) call['attachment'],
    ];
    await focus(tester);
    final board = kit.boardOf(tester);
    int bytes(int width) => width * width * 3 ~/ 4 * 4;
    Future<void> holds(int expected) async {
      for (
        var wait = 0;
        board.pictures.bytes != expected && wait < 300;
        wait++
      ) {
        await tester.runAsync(
          () => Future<void>.delayed(const Duration(milliseconds: 10)),
        );
        await tester.pump();
      }
      expect(board.pictures.bytes, expected);
    }

    final width = pictureWidth(200 * tester.view.devicePixelRatio);
    final sharp = math.min(1600, width * 4);
    await holds(bytes(width));
    board.zoomBy(4, .zero);
    await holds(bytes(sharp));
    for (var at = 1; at < 20; at++) {
      board.origin = Offset(0, at * 1000);
      board.zoomTo(4, .zero);
      await tester.pump();
      expect(reads().last, photos[at]);
      await holds(math.min(at + 1, DrawnImages.kept) * bytes(sharp));
    }
    expect(reads(), hasLength(21));
  });

  testWidgets('the eraser can take only the highlighter\'s marks', (
    tester,
  ) async {
    await showFocused(tester, [
      stroke(across(100)),
      stroke(across(100), color: InkName.yellow, pen: .highlighter),
    ]);
    await key(tester, .keyE);
    boardTools
      ..wholeEraser = true
      ..highlighterOnly = true;
    await draw(tester, [const Offset(200, 80), const Offset(200, 120)]);
    expect(lastEdit().remove, [kit.id('element 1')]);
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
    await key(tester, .keyR);
    await draw(tester, [const Offset(40, 60), const Offset(190, 130)]);
    await key(tester, .keyA);
    await draw(tester, [const Offset(200, 100), const Offset(400, 190)]);
    final [rectangle, arrow] = stored();
    expect(rectangle.shape, BridgeShape.rectangle);
    expect(frameOf(rectangle), const Rect.fromLTWH(40, 60, 150, 70));
    expect(arrow.shape, BridgeShape.line);
    expect(arrow.arrowhead, isTrue);
  });

  testWidgets('the eraser cuts a shape where it passes, and keeps the rest', (
    tester,
  ) async {
    BridgeElement shape(Rect frame, BridgeShape kind) => newElement(
      .shape,
      frame: frame,
      color: InkName.data1,
      width: 1,
      shape: kind,
    );
    await showFocused(tester, [
      shape(const .fromLTWH(20, 20, 120, 60), .rectangle),
      shape(const .fromLTWH(200, 20, 120, 60), .ellipse),
      shape(const .fromLTWH(380, 50, 120, 0), .line),
    ]);
    await key(tester, .keyE);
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

  testWidgets(
    'the lasso selects what it encloses; a drag moves it, ⌫ deletes',
    (tester) async {
      await showFocused(tester, [
        box(const .fromLTWH(100, 100, 80, 50), InkName.data1),
        box(const .fromLTWH(400, 100, 80, 50), InkName.data2),
      ]);
      await key(tester, .keyV);
      await draw(tester, [
        const Offset(80, 80),
        const Offset(220, 80),
        const Offset(220, 180),
        const Offset(80, 180),
        const Offset(80, 85),
      ]);
      expectOne(find.byKey(const Key('whiteboard delete')));
      await draw(tester, [const Offset(140, 125), const Offset(160, 145)]);
      final [moved] = lastEdit().change;
      expect(moved.id, kit.id('element 0'));
      expect((moved.x, moved.y), (120.0, 120.0));

      await key(tester, .backspace);
      expect(lastEdit().remove, [kit.id('element 0')]);
      expect(
        [for (final element in stored()) element.id],
        [kit.id('element 1')],
      );
    },
  );

  testWidgets('the text tool places a text box', (tester) async {
    await showFocused(tester);
    await key(tester, .keyT);
    await clickAt(tester, const Offset(120, 120));
    await tester.enterText(find.byKey(const Key('whiteboard text')), 'Lisbon');
    await tap(tester, find.byKey(const Key('whiteboard text')));
    expectOne(find.byKey(const Key('whiteboard text')));
    expect(kit.applied(.editDrawing), isEmpty);
    await clickAt(tester, const Offset(500, 300));
    final [text] = lastEdit().add;
    expect(text.kind, BridgeElementKind.text);
    expect(text.text, 'Lisbon');
    expect(text.x, 120);
  });

  testWidgets(
    'a typed text box leaves the board focused for the toolbar, and a click selects it',
    (tester) async {
      await showFocused(tester);
      await key(tester, .keyT);
      await clickAt(tester, const Offset(120, 120));
      await tester.enterText(
        find.byKey(const Key('whiteboard text')),
        'Lisbon',
      );
      await tap(tester, find.byKey(const ValueKey('tool lasso')));
      expectOne(find.byKey(const Key('whiteboard tools')));
      await clickAt(tester, const Offset(150, 125));
      expect(kit.boardOf(tester).selected, equals({stored().single.id}));
      await tester.tapAt(const Offset(5, 5));
      await tester.pumpAndSettle();
      expectNone(find.byKey(const Key('whiteboard tools')));
    },
  );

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

  testWidgets('⌘A selects everything on the board, ⌘⇧A is the app’s', (
    tester,
  ) async {
    await showFocused(tester);
    await key(tester, .keyP);
    await tester.sendKeyDownEvent(.shiftLeft);
    await chord(tester, .metaLeft, .keyA);
    await tester.sendKeyUpEvent(.shiftLeft);
    expect(boardTools.tool, BoardTool.pen);
    await chord(tester, .metaLeft, .keyA);
    expect(boardTools.tool, BoardTool.lasso);
  });

  testWidgets('a letter typed into a text box picks no tool', (tester) async {
    await showFocused(tester);
    await key(tester, .keyT);
    await clickAt(tester, const Offset(120, 120));
    await key(tester, .keyV);
    expect(boardTools.tool, BoardTool.text);
  });

  testWidgets('the hand drags the board, and Space-drag pans with any tool', (
    tester,
  ) async {
    await showFocused(tester);
    final board = kit.boardOf(tester);
    final before = board.origin;
    await key(tester, .keyH);
    await draw(tester, [const Offset(200, 200), const Offset(260, 240)]);
    expect(board.origin, before - const Offset(60, 40));
    await key(tester, .keyP);
    await tester.sendKeyDownEvent(.space);
    await draw(tester, [const Offset(200, 200), const Offset(180, 210)]);
    await tester.sendKeyUpEvent(.space);
    expect(board.origin, before - const Offset(40, 50));
    expect(kit.applied(.editDrawing), isEmpty);
  });

  List<Offset> loopAround(Offset centre, double radius) => [
    for (var step = 0; step <= 40; step++)
      centre + .fromDirection(math.pi * 2 * step / 40, radius),
  ];

  testWidgets(
    'a closed loop drawn with the pen, then tapped inside within a second, selects what it encloses',
    (tester) async {
      await showFocused(tester, [
        box(const .fromLTWH(160, 120, 80, 60), InkName.data1),
        box(const .fromLTWH(400, 120, 60, 60), InkName.data1),
      ]);
      await draw(tester, loopAround(const Offset(200, 150), 120));
      await clickAt(tester, const Offset(200, 150));
      expect(kit.boardOf(tester).selected, {kit.id('element 0')});
      expect(kit.applied(.editDrawing), isEmpty, reason: 'the loop is gone');
    },
  );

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
      box(const .fromLTWH(400, 200, 60, 60), InkName.data1),
    ]);
    await key(tester, .keyV);
    await draw(tester, [
      const Offset(60, 60),
      const Offset(340, 60),
      const Offset(340, 200),
      const Offset(60, 200),
      const Offset(60, 64),
    ]);
    await tap(tester, find.byKey(const Key('whiteboard convert to text')));
    await decoded(tester, until: () => recognized.isNotEmpty);

    expect(recognized, hasLength(1));
    expect(recognized.single.take(4), [137, 80, 78, 71], reason: 'a PNG');
    final edit = lastEdit();
    expect(edit.remove, [kit.id('element 0'), kit.id('element 1')]);
    final [text] = edit.add;
    expect(text.kind, BridgeElementKind.text);
    expect(text.text, 'Lisbon');
    expect(frameOf(text).left, 100.0);
    expect(frameOf(text).right, frameOf(stroke(across(160))).right);
    expect(kit.applied(.editDrawing), hasLength(1));
  }, skip: !Platform.isMacOS);

  testWidgets(
    'a stylus stroke on a blank Page starts a Whiteboard that keeps it',
    (tester) async {
      await kit.show(tester, const []);
      final start = tester.getCenter(find.byType(BlankLineInk));
      final pen = await tester.startGesture(start, kind: .stylus);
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

  testWidgets('a stylus Whiteboard whose creation ends after a person input '
      'keeps the drawing tool chosen since', (tester) async {
    await kit.show(tester, const []);
    kit.core.gate = Completer<void>();
    kit.core.gatedKinds = {.addWhiteboardBlock};
    final start = tester.getCenter(find.byType(BlankLineInk));
    final pen = await tester.startGesture(start, kind: .stylus);
    for (var step = 1; step <= 10; step++) {
      await pen.moveTo(start + Offset(step * 10.0, step * 3.0));
      await tester.pump(const Duration(milliseconds: 16));
    }
    await pen.up();
    await tester.pumpAndSettle();
    kit.workspace.dropPendingPlacements();
    boardTools.tool = .eraser;
    kit.core.gate!.complete();
    await decoded(tester);
    expect(boardTools.tool, BoardTool.eraser);
    kit.core.gate = null;
    kit.core.gatedKinds = null;
  });

  testWidgets('⋯ › Delete removes the Whiteboard', (tester) async {
    await kit.show(tester, [
      const TextPart('Intro'),
      const WhiteboardPart(),
      const TextPart('After'),
    ]);
    final board = kit.blockAt(1);
    expect(
      kit.core.followed.map((resource) => resource.block),
      contains(board),
    );
    await hover(tester);
    await tap(tester, find.byKey(const Key('whiteboard more')));
    await tap(tester, find.byKey(const ValueKey('whiteboard Delete')));
    expect(kinds(), [BridgeBlockKind.section]);
    expect(kit.texts, ['Intro', 'After']);
    expect(
      kit.core.followed.where((resource) => resource.block == board),
      isEmpty,
      reason: 'the board no longer follows its Block',
    );
  });

  testWidgets('a full-screen Whiteboard closes when its drawing is removed', (
    tester,
  ) async {
    await kit.show(tester, [
      const TextPart('Intro'),
      const WhiteboardPart(),
      const TextPart('After'),
    ]);
    await hover(tester);
    await tap(tester, find.byKey(const Key('whiteboard full screen')));
    expectOne(find.byKey(const Key('whiteboard done')));
    kit.change(mutation(.removeView, page: kit.page, view: kit.views[1].id));
    await tester.pumpAndSettle();
    expectNone(find.byKey(const Key('whiteboard done')));
  });
}
