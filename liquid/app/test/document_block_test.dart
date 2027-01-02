import 'dart:async';
import 'dart:math' as math;
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/drawing.dart';
import 'package:liquid/src/rust/api/media.dart';
import 'package:liquid/src/whiteboard/board.dart';
import 'package:liquid/src/whiteboard/board_controller.dart';
import 'package:liquid/src/whiteboard/ink_geometry.dart';
import 'package:liquid/src/workspace/media_block.dart';
import 'package:liquid/src/workspace/pdf_pages.dart';

import 'core_kit.dart';
import 'focus_kit.dart';

void main() {
  final kit = CoreKit(statusBar: true);
  late ui.Image page;
  final rendered = <(int, int)>[];

  setUp(() {
    rendered.clear();
    boardTools
      ..tool = .pen
      ..pen = .fountain
      ..wholeEraser = false
      ..highlighterOnly = false;
  });

  BoardController board(WidgetTester tester) => kit.boardOf(tester);

  void addInk(List<BridgeElement> ink) => kit.change(
    mutation(
      .editDrawing,
      page: kit.page,
      block: kit.blockAt(1),
      drawing: BridgeDrawingEdit(add: ink, change: const [], remove: const []),
    ),
  );

  Future<void> showPdf(
    WidgetTester tester, {
    List<BridgeElement> ink = const [],
    bool longPage = false,
    VoidCallback? closed,
    void Function(String path, List<Map<String, Object?>> notes)? saved,
    Future<List<PdfMatch>> Function(String query)? found,
    List<int> bytes = const [37, 80, 68, 70],
    bool sealed = false,
  }) async {
    page = (await tester.runAsync(() {
      final drawn = Completer<ui.Image>();
      ui.decodeImageFromPixels(
        .fromList(.filled(4 * 4, 255)),
        2,
        2,
        .rgba8888,
        drawn.complete,
      );
      return drawn.future;
    }))!;
    PdfPages document({bool byRange = false}) => PdfPages(
      const [Size(595, 842), Size(595, 842), Size(595, 842)],
      (index, width) async {
        rendered.add((index, width));
        return page.clone();
      },
      () async => closed?.call(),
      saveCopy: saved == null
          ? null
          : (path, notes) async => saved(path, notes),
      find: found,
      pageByPage: byRange,
      inSealedPage: sealed,
    );
    PdfPages.opener = (_) async => document();
    PdfPages.rangedOpener = (_, _) async => document(byRange: true);
    await kit.show(tester, [
      const TextPart('The flat, signed:'),
      MediaPart('Rental agreement.pdf', bytes),
      const TextPart('Key handover at 15:00.'),
      if (longPage) TextPart('Line\n' * 180),
    ], pdfRenderer: true);
    if (ink.isNotEmpty) addInk(ink);
    await tester.pumpAndSettle();
  }

  Future<void> hoverPdf(WidgetTester tester) async {
    final mouse = await tester.createGesture(kind: .mouse);
    await mouse.addPointer(location: tester.getCenter(keyed('document')));
    addTearDown(mouse.removePointer);
    await tester.pump();
  }

  Future<void> focusPdf(WidgetTester tester) async {
    await tap(tester, find.byKey(const Key('document')));
  }

  Future<void> scrollBoard(WidgetTester tester, double top) async {
    final controller = board(tester);
    controller
      ..origin = Offset(controller.origin.dx, top)
      ..notifyListeners();
    await tester.pumpAndSettle();
  }

  Offset screen(WidgetTester tester, Offset at) =>
      tester.getTopLeft(keyed('whiteboard canvas')) + board(tester).toView(at);

  Future<void> draw(WidgetTester tester, List<Offset> path) async {
    final gesture = await tester.startGesture(
      screen(tester, path.first),
      kind: .mouse,
    );
    for (final at in path.skip(1)) {
      await gesture.moveTo(screen(tester, at));
      await tester.pump(const Duration(milliseconds: 16));
    }
    await gesture.up();
    await tester.pumpAndSettle();
  }

  BridgeDrawingEdit lastEdit() => kit.applied(.editDrawing).last.drawing!;

  Future<void> openFullScreen(WidgetTester tester) async {
    final mouse = await tester.createGesture(kind: .mouse);
    await mouse.addPointer(location: tester.getCenter(keyed('document')));
    addTearDown(mouse.removePointer);
    await tester.pump();
    await tap(tester, find.byKey(const Key('document full screen')));
  }

  testWidgets('scrolling off a PDF note preserves its edit', (t) async {
    await showPdf(
      t,
      ink: [
        newElement(
          .note,
          frame: const Rect.fromLTWH(100, 100, 140, 140),
          color: InkName.yellow,
          width: 1,
          text: 'Before',
        ),
      ],
    );
    await focusPdf(t);
    boardTools.tool = .note;
    await tapAt(t, screen(t, frameOf(board(t).elements.single).center));
    await t.enterText(keyed('whiteboard text'), 'After');
    await scrollBoard(t, board(t).sheets.last.top);
    await focusPdf(t);
    expect(lastEdit().change.single.text, 'After');
  });

  testWidgets('moving between PDF pages preserves the binding target', (
    t,
  ) async {
    await showPdf(
      t,
      ink: [
        newElement(
          .shape,
          frame: const Rect.fromLTWH(100, 100, 120, 80),
          color: InkName.text,
          width: 1,
        ),
      ],
    );
    final b = board(t);
    final shape = b.elements.single;
    await b.edit(
      change: [
        changeOf(
          shape,
          frame: frameOf(shape)
              .shift(b.sheets[1].topLeft - b.sheets.first.topLeft),
        ),
      ],
    );
    await t.pumpAndSettle();
    final moved = kit.core
        .ask(.drawing, page: kit.page, block: kit.blockAt(1))
        .drawing!
        .elements
        .single;
    expect((moved.docPage, moved.id), (1, shape.id));
  });

  testWidgets('only the full screen PDF requests pages while open', (t) async {
    await showPdf(t);
    await openFullScreen(t);
    final b = board(t);
    b.hold();
    kit.core.asked.clear();
    b
      ..zoom = 0.8
      ..origin = Offset.zero
      ..notifyListeners()
      ..notifyListeners();
    await t.pump();
    final reads = kit.core.asked.where((q) => q.kind == .drawing).length;
    b
      ..zoom = 2
      ..notifyListeners()
      ..release();
    await t.pumpAndSettle();
    expect(reads, 1);
  });

  testWidgets('a PDF shows its pages, and full screen pages', (tester) async {
    await showPdf(tester);
    expectOne(find.byKey(const Key('document')));
    expectOne(find.text('1 / 3'));
    expect(board(tester).sheets, hasLength(3));
    expect(rendered.map((page) => page.$1), contains(0));
    expect(
      rendered.map((page) => page.$1),
      isNot(contains(2)),
      reason: 'only pages in view are drawn',
    );

    await openFullScreen(tester);
    expectOne(find.text('Rental agreement.pdf'));
    await key(tester, .arrowDown);
    expectOne(find.text('2 / 3'));
    await key(tester, .arrowDown);
    expectOne(find.text('3 / 3'));
  });

  testWidgets('scrolling away keeps the PDF position, zoom and picture', (
    tester,
  ) async {
    var closed = false;
    await showPdf(tester, longPage: true, closed: () => closed = true);
    final open = PdfPages.opener!;
    final ready = Completer<void>();
    PdfPages.opener = (bytes) => ready.future.then((_) => open(bytes));
    final scroll = Scrollable.of(tester.element(keyed('document'))).position;
    board(tester).zoom = .7;
    await scrollBoard(tester, 1800);
    final origin = board(tester).origin;
    rendered.clear();
    scroll.jumpTo(3000);
    await tester.pumpAndSettle();
    expect(keyed('document'), findsNothing);
    expect(closed, isTrue);
    scroll.jumpTo(0);
    await tester.pumpAndSettle();
    expectOne(keyed('document'));
    expect(board(tester).origin, origin);
    ready.complete();
    await tester.pumpAndSettle();
    expect(board(tester).origin, origin);
    expect(board(tester).zoom, .7);
    expect(rendered, isEmpty);
  });

  testWidgets('Save as writes the notes into a copy of the PDF', (
    tester,
  ) async {
    final saved = <(String, List<Map<String, Object?>>)>[];
    final chooser = MediaPlatform.saveLocation;
    addTearDown(() => MediaPlatform.saveLocation = chooser);
    MediaPlatform.saveLocation = (name) async => '/Copies/$name';
    await showPdf(
      tester,
      saved: (path, notes) => saved.add((path, notes)),
      ink: [
        BridgeElement(
          kind: .stroke,
          x: 100,
          y: 100,
          w: 50,
          h: 10,
          rotation: 0,
          color: 'text',
          width: 1,
          docPage: 1,
          pen: .fountain,
          points: packPoints(const [InkPoint(10, 10), InkPoint(60, 20)]),
          shape: .line,
          seed: 1,
          arrowhead: false,
          corners: Float64List(0),
          text: '',
          binding: const BridgeBinding(),
        ),
      ],
    );
    await hoverPdf(tester);
    await tap(tester, find.byKey(const Key('document save')));
    expect(saved.single.$1, '/Copies/Rental agreement.pdf');
    expect(saved.single.$2.map((page) => page['index']), [1]);
  });

  testWidgets('Save as writes shapes and turned ink as they are seen', (
    tester,
  ) async {
    final saved = <Map<String, Object?>>[];
    final chooser = MediaPlatform.saveLocation;
    addTearDown(() => MediaPlatform.saveLocation = chooser);
    MediaPlatform.saveLocation = (name) async => '/Copies/$name';
    final ink = [const InkPoint(10, 10), const InkPoint(60, 20)];
    await showPdf(
      tester,
      saved: (path, notes) => saved.addAll(notes),
      ink: [
        newElement(
          .shape,
          frame: const .fromLTWH(200, 300, 120, 60),
          color: InkName.data1,
          width: 1,
        ),
        newElement(
          .stroke,
          frame: const .fromLTWH(100, 100, 50, 10),
          rotation: math.pi / 2,
          color: InkName.text,
          width: 1,
          points: packPoints(ink),
        ),
        newElement(
          .stroke,
          frame: const .fromLTWH(400, 500, 0, 0),
          color: InkName.text,
          width: 1,
          points: packPoints(const [InkPoint(0, 0)]),
        ),
        newElement(
          .note,
          frame: const .fromLTWH(20, 20, 160, 160),
          color: InkName.yellow,
          width: 1,
          text: 'Meter 4711',
        ),
        newElement(
          .text,
          frame: const .fromLTWH(20, 600, 100, 20),
          rotation: 1,
          color: InkName.text,
          width: 1,
          text: 'Askew',
        ),
      ],
    );
    await hoverPdf(tester);
    await tap(tester, find.byKey(const Key('document save')));
    expectOne(find.textContaining('the turn of text'));
    final note = (saved.single['text']! as List<Map<String, Object?>>).first;
    expect(note['paper'], isNotNull);
    expect((note['color']! as List<double>).first, lessThan(.5));
    final paths = [
      for (final path in saved.single['ink']! as List<Map<String, Object?>>)
        path['points']! as List<double>,
    ];
    expect(paths.removeLast(), hasLength(4), reason: 'a dot stays a line');
    final turned = paths.removeLast();
    for (final (at, value) in [130.0, 762.0, 120.0, 712.0].indexed) {
      expect(turned[at], closeTo(value, 0.1));
    }
    final outline = [for (final path in paths) ...path];
    final across = [for (var at = 0; at < outline.length; at += 2) outline[at]];
    final up = [for (var at = 1; at < outline.length; at += 2) outline[at]];
    expect(across.reduce(math.min), closeTo(200, 8));
    expect(across.reduce(math.max), closeTo(320, 8));
    expect(up.reduce(math.min), closeTo(842 - 360, 8));
    expect(up.reduce(math.max), closeTo(842 - 300, 8));
  });

  testWidgets('ink shows on every page of the window, however dense', (
    tester,
  ) async {
    BridgeElement dense(int page, int points) => newElement(
      .stroke,
      frame: const .fromLTWH(10, 10, 100, 7),
      color: InkName.text,
      width: 1,
      docPage: page,
      points: packPoints([
        for (var at = 0; at < points; at++) InkPoint(at % 100, at % 7),
      ]),
    );
    await showPdf(
      tester,
      ink: [...List.filled(100, dense(0, 10000)), dense(1, 2)],
    );
    expect(board(tester).elements.map((e) => e.docPage).toSet(), {0, 1});
  });

  testWidgets('ink lands on the page it is drawn on', (tester) async {
    await showPdf(tester);
    await focusPdf(tester);
    final second = board(tester).sheets[1];
    await scrollBoard(tester, second.top - 20);
    await draw(tester, [
      second.topLeft + const Offset(100, 100),
      second.topLeft + const Offset(200, 110),
    ]);
    final [stroke] = lastEdit().add;
    expect(stroke.docPage, 1);
    expect(stroke.x, closeTo(100, 1));
    expect(stroke.y, closeTo(100, 1));
    expectOne(find.text('2 / 3'));
  });

  testWidgets('an image moved to another page keeps its picture', (
    tester,
  ) async {
    await showPdf(tester);
    final media = BridgeMedia(
      name: 'Stamp.png',
      mediaType: 'image/png',
      attachment: kit.core.now((bridge) => bridge.addBytes(bytes: [1])),
      size: 1,
    );
    addInk([
      newElement(
        .image,
        frame: const .fromLTWH(100, 100, 40, 30),
        color: InkName.text,
        width: 1,
        media: media,
      ),
    ]);
    await tester.pumpAndSettle();
    final notes = board(tester);
    final second = notes.sheets[1].topLeft + const Offset(100, 100);
    await notes.edit(
      change: [
        changeOf(notes.elements.single, frame: second & const Size(40, 30)),
      ],
    );
    await tester.pumpAndSettle();
    final moved = kit.core
        .ask(.drawing, page: kit.page, block: kit.blockAt(1))
        .drawing!
        .elements
        .single;
    expect((moved.docPage, moved.media), (1, media));
  });

  for (final sealed in [false, true]) {
    final which = sealed ? 'in the sealed preview' : 'over 100 MiB';
    testWidgets('a PDF $which says what its copy leaves out first', (
      tester,
    ) async {
      final asked = <String>[];
      final (chooser, limit) = (MediaPlatform.saveLocation, maxShown);
      addTearDown(() => MediaPlatform.saveLocation = chooser);
      addTearDown(() => maxShown = limit);
      expect(limit, 100 << 20);
      if (!sealed) maxShown = 1000;
      MediaPlatform.saveLocation = (name) async {
        asked.add(name);
        return null;
      };
      await showPdf(
        tester,
        sealed: sealed,
        bytes: Uint8List(1001),
        ink: [
          newElement(
            .note,
            frame: const .fromLTWH(100, 100, 80, 50),
            color: InkName.data1,
            width: 1,
          ),
        ],
      );
      await hoverPdf(tester);
      await tap(tester, find.byKey(const Key('document save')));
      expect(asked, ['Rental agreement.pdf']);
      expectOne(find.textContaining('what is drawn on it'));
    });
  }

  for (final refused in [false, true]) {
    testWidgets('Save as waits for pending ink, refused $refused', (t) async {
      final saved = <Map<String, Object?>>[];
      final chooser = MediaPlatform.saveLocation;
      addTearDown(() => MediaPlatform.saveLocation = chooser);
      MediaPlatform.saveLocation = (name) async => '/Copies/$name';
      await showPdf(
        t,
        saved: (path, notes) => saved.addAll(notes),
        ink: [
          newElement(
            .note,
            frame: const .fromLTWH(300, 180, 90, 90),
            color: InkName.yellow,
            width: 1,
            text: 'Sign',
          ),
        ],
      );
      await focusPdf(t);
      final at = board(t).sheets.first.topLeft;
      kit.core.gate = Completer<void>();
      kit.core.gatedKinds = {.editDrawing};
      await t.dragFrom(
        screen(t, at + const Offset(100, 100)),
        const Offset(120, 10),
      );
      await t.pumpAndSettle();
      expect(board(t).elements, hasLength(2));
      await hoverPdf(t);
      await tap(t, find.byKey(const Key('document save')));
      expect(saved, isEmpty);
      if (refused) kit.core.refuseNext = 1;
      await letArrive(t, kit.core.gate!);
      if (refused) {
        expect(saved, isEmpty);
        return;
      }
      expect(lastEdit().add.single.kind, BridgeElementKind.stroke);
      expect(saved.single['text'], hasLength(1));
      expect(saved.single['ink'], isNotEmpty);
    });
  }
}
