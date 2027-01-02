import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:math' as math;

import 'package:desktop_drop/desktop_drop.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/drawing.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/rust/third_party/liquid_core.dart';
import 'package:liquid/src/whiteboard/board.dart';
import 'package:liquid/src/whiteboard/board_controller.dart';
import 'package:liquid/src/whiteboard/ink_geometry.dart';
import 'package:liquid/src/whiteboard/ink_text.dart';
import 'package:liquid/src/workspace/media_block.dart';
import 'package:liquid/src/workspace/paste.dart';
import 'package:liquid/src/workspace/whiteboard_block.dart';

import 'core_kit.dart';
import 'focus_kit.dart';

List<Offset> across(double y, {double step = 5}) => [
  for (var x = 100.0; x <= 300; x += step) Offset(x, y),
];

BridgeElement stroke(
  List<Offset> points, {
  String color = InkName.data3,
  Pen pen = .ball,
}) {
  final ink = [for (final at in points) InkPoint(at.dx, at.dy)];
  return newElement(
    .stroke,
    frame: pointsBounds(ink),
    color: color,
    width: 1,
    pen: pen,
    points: packPoints(ink),
  );
}

BridgeElement box(Rect frame, String color) =>
    newElement(.shape, frame: frame, color: color, width: 1);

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
      tester.getTopLeft(keyed('whiteboard canvas')) + at + const Offset(20, 20);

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

  testWidgets('a full screen drop places the picture at the pointer', (
    t,
  ) async {
    await showFocused(t);
    await hover(t);
    await tapKey(t, 'whiteboard full screen');
    final zone = inside(
      keyed('whiteboard full'),
      find.byWidgetPredicate((w) => w is DropTarget && w.enable),
    );
    expectOne(zone);
    final file = File(kit.core.file('stamp.png'))
      ..writeAsBytesSync(
        base64Decode(
          'iVBORw0KGgoAAAANSUhEUgAAACgAAAAeCAIAAADRv8uKAAAAK0lEQVR4nO3NMQ0AAAgDsMlBNnKQhQw4mvRvputExGKxWCwWi8VisVj8N158a1NqSEcsCQAAAABJRU5ErkJggg==',
        ),
      );
    const at = Offset(110, 120);
    final expected = kit.boardOf(t).toBoard(at);
    t.widget<DropTarget>(zone).onDragDone!(
      DropDoneDetails(
        files: [DropItemFile(file.path)],
        localPosition: at,
        globalPosition: t.getTopLeft(zone) + at,
      ),
    );
    await answer(t, 'The image', () => stored().isNotEmpty);
    expect(frameOf(stored().single).topLeft, expected);
  });

  testWidgets('an unreadable image stays available as a file', (t) async {
    await showFocused(t);
    unawaited(
      kit.boardOf(t).placeFiles([
        MediaSource.bytes('Broken.png', Uint8List.fromList([1])),
      ], Offset.zero),
    );
    await answer(
      t,
      'The file',
      () => stored().isNotEmpty || kinds().length > 1,
    );
    expect(stored(), isEmpty);
    expect(kinds().last, BridgeBlockKind.media);
  });

  testWidgets('clicking above a label reopens it', (t) async {
    await showFocused(t, [
      box(const Rect.fromLTWH(100, 100, 200, 150), InkName.yellow),
    ]);
    boardTools.tool = .text;
    await clickAt(t, const Offset(180, 150));
    await t.enterText(keyed('whiteboard text'), 'Start');
    await focus(t);
    boardTools.tool = .text;
    await clickAt(t, const Offset(180, 110));
    expect(
      t.widget<TextField>(keyed('whiteboard text')).controller!.text,
      'Start',
    );
  });

  Future<void> fullNote(WidgetTester t, String text) async {
    await focus(t);
    await hover(t);
    await tapKey(t, 'whiteboard full screen');
    boardTools.tool = .note;
    final canvas = inside(keyed('whiteboard full'), keyed('whiteboard canvas'));
    await t.tapAt(t.getTopLeft(canvas) + const Offset(140, 180));
    await t.pumpAndSettle();
    await t.enterText(keyed('whiteboard text'), text);
  }

  testWidgets(
    'Done saves a full length note and holds oversized text through Escape and quit',
    (t) async {
      await kit.show(t, const [WhiteboardPart()]);
      final text = 'n' * 10000;
      await fullNote(t, '${text}x');
      await tapKey(t, 'whiteboard done');
      expectOne(keyed('whiteboard full'));
      await key(t, .escape);
      final field = keyed('whiteboard text');
      final editor = t.widget<TextField>(field);
      expect(editor.controller!.text, '${text}x');
      expect(editor.focusNode!.hasFocus, isTrue);
      expect(await kit.workspace.mayClose(() {}), isFalse);
      await t.enterText(field, text);
      await tapKey(t, 'whiteboard done');
      expectNone(keyed('whiteboard full'));
      expect(stored().single.text, text);
    },
  );

  for (final close in [true, false]) {
    testWidgets(
      'oversized text can be recovered after ${close ? 'closing the tab' : 'changing Pages'}',
      (t) async {
        final page = CoreKit(statusBar: true);
        await page.show(t, const [WhiteboardPart()]);
        final text = 'n' * 10001;
        await fullNote(t, text);
        if (close) {
          await chord(t, .metaLeft, .keyW);
        } else {
          page.workspace.newPage(page.core.areas.single.id);
          await t.pumpAndSettle();
        }
        expectNone(keyed('whiteboard text'));
        String? copied;
        final write = writeClipboard;
        addTearDown(() => writeClipboard = write);
        writeClipboard = (value) async {
          copied = value;
        };
        await tap(t, find.text('Copy text'));
        expect(copied, text);
      },
    );
  }

  testWidgets('an oversized note remains editable', (t) async {
    final page = CoreKit(statusBar: true);
    await page.show(t, const [WhiteboardPart()]);
    await focus(t);
    boardTools.tool = .note;
    await clickAt(t, const Offset(100, 100));
    final text = 'a' * 10001;
    await t.enterText(keyed('whiteboard text'), text);
    await focus(t);
    expect(
      t.widget<TextField>(keyed('whiteboard text')).controller!.text,
      text,
    );
    expect(find.textContaining('10,000'), findsOneWidget);
    await t.enterText(keyed('whiteboard text'), 'Corrected');
    await focus(t);
    expect(
      page.applied(.editDrawing).single.drawing!.add.single.text,
      'Corrected',
    );
  });

  testWidgets('partial erasing leaves the note under a stroke', (t) async {
    await showFocused(t, [
      newElement(
        .note,
        frame: const Rect.fromLTWH(150, 50, 100, 100),
        color: InkName.yellow,
        width: 1,
      ),
      stroke(across(100)),
    ]);
    await key(t, .keyE);
    await draw(t, [const Offset(200, 80), const Offset(200, 120)]);
    expect(lastEdit().remove, [kit.id('element 1')]);
  });

  testWidgets('a closed loop keeps the pen used to draw it', (t) async {
    await showFocused(t);
    await draw(t, [
      for (var step = 0; step <= 24; step++)
        const Offset(200, 220) + .fromDirection(step * math.pi / 12, 50),
    ]);
    await key(t, .keyM);
    await t.pumpAndSettle();
    expect(stored().single.pen, Pen.fountain);
  });

  testWidgets('a custom pen keeps its ink and width across tool changes', (
    tester,
  ) async {
    await showFocused(tester);
    await tapKey(tester, 'tool pen');
    await tapKey(tester, 'variant brush');
    await tapKey(tester, 'custom color');
    await tapKey(tester, 'grid #1971c2');
    await tap(tester, inside(keyed('whiteboard widths'), find.text('L')));
    await tapKey(tester, 'tool eraser');
    await tapKey(tester, 'tool eraser');
    await tapKey(tester, 'variant whole');
    await tapKey(tester, 'tool pen');
    await draw(tester, across(145));
    final pen = lastEdit().add.single;
    expect((pen.pen, pen.width, pen.color), (Pen.brush, 2, '#1971c2'));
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
      await tester.sendKeyDownEvent(.shiftLeft);
      await chord(tester, .metaLeft, .keyA);
      await tester.sendKeyUpEvent(.shiftLeft);
      expect(boardTools.tool, BoardTool.pen);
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
      expect(drawing().style, DrawingStyle.clean);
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
      await answer(tester, 'The pasted image', () => stored().isNotEmpty);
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

  testWidgets('what the eraser leaves stays under a later stroke', (
    tester,
  ) async {
    await showFocused(tester);
    await draw(tester, across(100));
    await draw(tester, across(200));
    await key(tester, .keyE);
    final gate = kit.core.gate = Completer<void>();
    kit.core.gatedKinds = {.editDrawing};
    await draw(tester, [const Offset(200, 80), const Offset(200, 120)]);
    expect(kit.boardOf(tester).elements, hasLength(3));
    expect(kit.boardOf(tester).elements.last.y, greaterThan(150));
    gate.complete();
    await tester.pumpAndSettle();
    expect(kit.boardOf(tester).elements.map((e) => e.id), [
      for (final element in stored()) element.id,
    ]);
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
    final origin = kit.boardOf(tester).origin;
    await tester.sendKeyDownEvent(.space);
    await draw(tester, [const Offset(200, 200), const Offset(180, 210)]);
    await tester.sendKeyUpEvent(.space);
    expect(kit.boardOf(tester).origin, origin + const Offset(20, -10));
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

  testWidgets('undo drops a loop that still waits for the lasso', (
    tester,
  ) async {
    await showFocused(tester);
    await draw(tester, across(100));
    await draw(tester, [
      for (var step = 0; step <= 24; step++)
        const Offset(200, 220) + .fromDirection(step * math.pi / 12, 50),
    ]);
    final first = stored().single.id;
    await undo(tester);
    await tester.pump(const Duration(seconds: 2));
    await tester.pumpAndSettle();
    expect(stored().single.id, first);
    await undo(tester);
    expect(stored(), isEmpty);
  });

  testWidgets('quitting saves a focused note once', (tester) async {
    await showFocused(tester);
    boardTools.tool = .note;
    await clickAt(tester, const Offset(120, 120));
    await tester.enterText(keyed('whiteboard text'), 'Still typing');
    await kit.workspace.drain();
    expect(stored().single.text, 'Still typing');
    await tester.pumpAndSettle();
    expect(kit.applied(.editDrawing), hasLength(1));
  });

  testWidgets('quitting ends a stroke before pointer up', (tester) async {
    await showFocused(tester);
    final pen = await tester.startGesture(
      screen(tester, const Offset(120, 120)),
      kind: .mouse,
    );
    await pen.moveBy(const Offset(100, 0));
    await kit.workspace.drain();
    expect(stored().single.kind, BridgeElementKind.stroke);
    await pen.up();
    await tester.pumpAndSettle();
    expect(stored().single.kind, BridgeElementKind.stroke);
  });

  testWidgets('a letter typed into a text box picks no tool', (tester) async {
    await showFocused(tester);
    await key(tester, .keyT);
    await clickAt(tester, const Offset(120, 120));
    await key(tester, .keyV);
    expect(boardTools.tool, BoardTool.text);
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
    await answer(
      tester,
      'The recognized text',
      () => stored().any((element) => element.kind == .text),
    );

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

  testWidgets('strokes on a blank Page wait for the Whiteboard in order', (
    tester,
  ) async {
    await kit.show(tester, const []);
    final gate = kit.core.gate = Completer<void>();
    kit.core.gatedKinds = {.addWhiteboardBlock};
    final start = tester.getCenter(find.byType(BlankLineInk));
    Future<TestGesture> begin(double length) async {
      final pen = await tester.startGesture(start, kind: .stylus);
      await pen.moveTo(start + Offset(length, 4));
      await tester.pump(const Duration(milliseconds: 16));
      return pen;
    }

    await (await begin(30)).up();
    await (await begin(60)).up();
    final third = await begin(90);
    gate.complete();
    await tester.pumpAndSettle();
    expect(find.byType(BlankLineInk), findsNothing);
    await third.moveTo(start + const Offset(120, 4));
    await third.up();
    await tester.pumpAndSettle();
    expect(kinds(), [BridgeBlockKind.whiteboard]);
    expect(stored().map((stroke) => stroke.w), [30.0, 60.0, 120.0]);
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

  testWidgets('a late Whiteboard takes no focus after other input', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('')]);
    await tapAndPump(tester, section(0));
    await typeIn(tester, '/');
    await typeIn(tester, 'whiteboard');
    kit.core.gate = Completer<void>();
    kit.core.gatedKinds = {.addWhiteboardBlock};
    await key(tester, .enter);
    kit.core.gate!.complete();
    await tester.idle();
    kit.workspace.dropPendingPlacements();
    await tester.pump();
    await tester.pump();
    expect(FocusManager.instance.primaryFocus?.debugLabel, isNot('Drawing'));
  });

  testWidgets('the tools of a full-screen Whiteboard keep clear of the zoom in the smallest '
      'window', (tester) async {
    await kit.show(tester, [const TextPart('Intro'), const WhiteboardPart()]);
    await hover(tester);
    await tap(tester, find.byKey(const Key('whiteboard full screen')));
    await tester.binding.setSurfaceSize(const Size(400, 360));
    await tester.pumpAndSettle();
    expectOne(find.byKey(const Key('whiteboard done')));
    final tools = tester.getRect(find.byKey(const Key('whiteboard tools')));
    expect(
      tools.overlaps(tester.getRect(find.byKey(const Key('whiteboard zoom')))),
      isFalse,
    );
  });

  void elsewhere({
    List<BridgeElement> add = const [],
    List<BridgeElementChange> change = const [],
  }) {
    kit.change(
      mutation(
        .editDrawing,
        page: kit.page,
        block: kit.views.single.block,
        drawing: BridgeDrawingEdit(add: add, remove: const [], change: change),
      ),
    );
  }

  Rect frameAt(double x) => Rect.fromLTWH(x, 100, 80, 80);

  Future<BoardController> heldShape(WidgetTester t) async {
    await showFocused(t, [box(frameAt(100), InkName.yellow)]);
    kit.core.gate = Completer<void>();
    kit.core.gatedKinds = {.editDrawing};
    return kit.boardOf(t);
  }

  testWidgets('moving a shape keeps another writer’s new shape', (t) async {
    final board = await heldShape(t);
    final move = changeOf(stored().single, frame: frameAt(190));
    unawaited(board.edit(change: [move]));
    elsewhere(add: [box(frameAt(300), InkName.yellow)]);
    await letArrive(t, kit.core.gate!);
    expect(stored().map((e) => e.x), [190, 300]);
  });

  testWidgets('queued style edits cannot undo a concurrent move', (t) async {
    final board = await heldShape(t);
    final shape = stored().single;
    for (final width in [2, 0]) {
      unawaited(board.edit(change: [changeOf(shape, width: width)]));
    }
    elsewhere(change: [changeOf(shape, frame: frameAt(190))]);
    await letArrive(t, kit.core.gate!);
    expect(stored().single.x, 190);
    expect(stored().single.width, 0);
  });

  for (final conflict in [false, true]) {
    testWidgets('editing a moved note, concurrent text edit $conflict', (
      t,
    ) async {
      await showFocused(t, [
        newElement(
          .note,
          frame: const .fromLTWH(100, 100, 160, 160),
          color: InkName.yellow,
          width: 1,
          text: 'Old',
        ),
      ]);
      boardTools.tool = .note;
      await clickAt(t, const Offset(140, 140));
      await t.enterText(keyed('whiteboard text'), 'New');
      final note = stored().single;
      final change = changeOf(
        note,
        frame: frameOf(note).shift(const Offset(90, 0)),
        text: conflict ? 'Other' : null,
      );
      elsewhere(change: [change]);
      await t.pumpAndSettle();
      expect(kit.boardOf(t).elements.single.x, 190);
      await key(t, .escape);
      expect(stored().single.text, conflict ? 'Other' : 'New');
      expect(stored().single.x, 190);
    });
  }
}
