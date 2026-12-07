import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/drawing.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/whiteboard/board.dart';
import 'package:liquid/src/whiteboard/board_controller.dart';
import 'package:liquid/src/whiteboard/ink_geometry.dart';
import 'package:liquid/src/workspace/media_block.dart';
import 'package:liquid/src/workspace/pdf_pages.dart';

import 'card_harness.dart';
import 'fake_workspace.dart';
import 'focus_kit.dart';
import 'page_kit.dart';

final tramPng = base64Decode(
  'iVBORw0KGgoAAAANSUhEUgAAACgAAAAeCAIAAADRv8uKAAAAK0lEQVR4nO3NMQ0AAAgDsMlBNnKQ'
  'hQw4mvRvputExGKxWCwWi8VisVj8N158a1NqSEcsCQAAAABJRU5ErkJggg==',
);

void main() {
  final kit = PageKit(statusBar: true);
  late ui.Image page;
  final rendered = <(int, int)>[];

  setUp(() {
    rendered.clear();
    boardTools
      ..tool = BoardTool.pen
      ..pen = BridgePen.fountain
      ..wholeEraser = false
      ..highlighterOnly = false;
  });

  Future<void> showPdf(
    WidgetTester tester, {
    List<Size> sizes = const [Size(595, 842), Size(595, 842), Size(595, 842)],
    List<BridgeElement> ink = const [],
    void Function(String path, List<Map<String, Object?>> notes)? saved,
    Future<List<PdfMatch>> Function(String query)? found,
    Future<PdfText> Function(int index, Offset from, Offset to)? selected,
    List<int> bytes = const [37, 80, 68, 70],
  }) async {
    page = (await tester.runAsync(() {
      final drawn = Completer<ui.Image>();
      ui.decodeImageFromPixels(
        Uint8List.fromList(List.filled(4 * 4, 255)),
        2,
        2,
        ui.PixelFormat.rgba8888,
        drawn.complete,
      );
      return drawn.future;
    }))!;
    PdfPages document({bool byRange = false}) => PdfPages(
      sizes,
      (index, width) async {
        rendered.add((index, width));
        return page.clone();
      },
      () async {},
      saveCopy: saved == null
          ? null
          : (path, notes) async => saved(path, notes),
      find: found,
      select: selected,
      pageByPage: byRange,
    );
    PdfPages.opener = (_) async => document();
    PdfPages.rangedOpener = (_, _) async => document(byRange: true);
    await kit.show(tester, [
      const TextPart('The flat, signed:'),
      MediaPart('Rental agreement.pdf', bytes),
      const TextPart('Key handover at 15:00.'),
    ], pdfRenderer: true);
    if (ink.isNotEmpty) {
      final block = kit.fake.media.keys.single;
      kit.fake.whiteboards[block] = BridgeDrawing(
        style: BridgeDrawingStyle.handDrawn,
        elements: [
          for (final (index, element) in ink.indexed)
            withId(element, 'ink $index'),
        ],
      );
      await kit.boardOf(tester).read();
    }
    await tester.pumpAndSettle();
  }

  Future<void> hoverPdf(WidgetTester tester) async {
    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    await mouse.addPointer(
      location: tester.getCenter(find.byKey(const Key('document'))),
    );
    addTearDown(mouse.removePointer);
    await tester.pump();
  }

  Future<void> focusPdf(WidgetTester tester) async {
    await tester.tap(find.byKey(const Key('document')));
    await tester.pumpAndSettle();
  }

  Future<void> settleImage(WidgetTester tester) async {
    await tester.runAsync(() => Future<void>.delayed(Duration.zero));
    await tester.pumpAndSettle();
    await tester.runAsync(() => Future<void>.delayed(Duration.zero));
    await tester.pumpAndSettle();
  }

  BoardController board(WidgetTester tester) => kit.boardOf(tester);

  Future<void> scrollBoard(WidgetTester tester, double top) async {
    final controller = board(tester);
    controller
      ..origin = Offset(controller.origin.dx, top)
      ..notifyListeners();
    await tester.pumpAndSettle();
  }

  Offset screen(WidgetTester tester, Offset at) =>
      tester.getTopLeft(find.byKey(const Key('whiteboard canvas'))) +
      board(tester).toView(at);

  Future<void> draw(WidgetTester tester, List<Offset> path) async {
    final gesture = await tester.startGesture(
      screen(tester, path.first),
      kind: PointerDeviceKind.mouse,
    );
    for (final at in path.skip(1)) {
      await gesture.moveTo(screen(tester, at));
      await tester.pump(const Duration(milliseconds: 16));
    }
    await gesture.up();
    await tester.pumpAndSettle();
  }

  BridgeDrawingEdit lastEdit() =>
      kit.applied(BridgeMutationKind.editDrawing).last.drawing!;

  Future<void> openFullScreen(WidgetTester tester) async {
    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    await mouse.addPointer(
      location: tester.getCenter(find.byKey(const Key('document'))),
    );
    addTearDown(mouse.removePointer);
    await tester.pump();
    await tester.tap(find.byKey(const Key('document full screen')));
    await tester.pumpAndSettle();
  }

  testWidgets('a PDF shows its pages, and full screen pages', (tester) async {
    await showPdf(tester);
    expect(find.byKey(const Key('document')), findsOneWidget);
    expect(find.text('1 / 3'), findsOneWidget);
    expect(board(tester).sheets, hasLength(3));
    expect(rendered.map((page) => page.$1), contains(0));
    expect(
      rendered.map((page) => page.$1),
      isNot(contains(2)),
      reason: 'only pages in view are drawn',
    );

    await openFullScreen(tester);
    expect(find.text('Rental agreement.pdf'), findsOneWidget);
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
    await tester.pumpAndSettle();
    expect(find.text('2 / 3'), findsOneWidget);
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
    await tester.pumpAndSettle();
    expect(find.text('3 / 3'), findsOneWidget);
  });

  testWidgets('arrows step page by page on short pages, the next one in view', (
    tester,
  ) async {
    await showPdf(
      tester,
      sizes: const [Size(595, 200), Size(595, 200), Size(595, 200)],
    );
    await openFullScreen(tester);
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
    await tester.pumpAndSettle();
    expect(find.text('2 / 3'), findsOneWidget);
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowUp);
    await tester.pumpAndSettle();
    expect(find.text('1 / 3'), findsOneWidget);
  });

  testWidgets('a PDF that fails to open is shown as its file, not as loading', (
    tester,
  ) async {
    PdfPages.opener = (_) async => throw PlatformException(code: 'boom');
    await kit.show(tester, [
      const TextPart('The flat, signed:'),
      const MediaPart('Rental agreement.pdf', [37, 80, 68, 70]),
    ], pdfRenderer: true);
    expect(find.byKey(const Key('document loading')), findsNothing);
    expect(find.textContaining('Liquid could not show'), findsOneWidget);
    expect(find.text('Rental agreement.pdf'), findsOneWidget);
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
          kind: BridgeElementKind.stroke,
          x: 100,
          y: 100,
          w: 50,
          h: 10,
          rotation: 0,
          color: 'text',
          width: 1,
          docPage: 1,
          pen: BridgePen.fountain,
          points: packPoints(const [InkPoint(10, 10), InkPoint(60, 20)]),
          shape: BridgeShape.line,
          seed: 1,
          arrowhead: false,
          corners: Float64List(0),
          text: '',
          binding: const BridgeBinding(),
        ),
      ],
    );
    await hoverPdf(tester);
    await tester.tap(find.byKey(const Key('document save')));
    await tester.pumpAndSettle();
    expect(saved.single.$1, '/Copies/Rental agreement.pdf');
    expect(saved.single.$2.map((page) => page['index']), [1]);
  });

  testWidgets('find steps through a document\'s matches and says where it is', (
    tester,
  ) async {
    await showPdf(
      tester,
      found: (query) async => [
        PdfMatch(0, const Rect.fromLTWH(10, 10, 50, 10)),
        PdfMatch(2, const Rect.fromLTWH(20, 30, 50, 10)),
      ],
    );
    await hoverPdf(tester);
    await tap(tester, find.byKey(const Key('document find')));
    await tester.enterText(
      find.byKey(const Key('document find field')),
      'lease',
    );
    await tester.pumpAndSettle();
    expect(find.text('1 of 2'), findsOneWidget);
    expect(board(tester).pages!.marks, hasLength(2));

    await tap(tester, find.byKey(const Key('document find next')));
    expect(find.text('2 of 2'), findsOneWidget);
    expect(board(tester).pages!.current, 1);

    await tap(tester, find.byKey(const Key('document find close')));
    expectNone(find.byKey(const Key('document find field')));
    expect(board(tester).pages!.marks, isEmpty);
  });

  testWidgets('a search without matches says so', (tester) async {
    await showPdf(tester, found: (query) async => const []);
    await hoverPdf(tester);
    await tap(tester, find.byKey(const Key('document find')));
    await tester.enterText(find.byKey(const Key('document find field')), 'zzz');
    await tester.pumpAndSettle();
    expect(find.text('No results'), findsOneWidget);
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
    expect(find.text('2 / 3'), findsOneWidget);
  });

  testWidgets('a stroke is cut at an edge; gaps draw nothing', (tester) async {
    await showPdf(tester);
    await focusPdf(tester);
    final first = board(tester).sheets.first;
    await scrollBoard(tester, first.bottom - 100);
    await draw(tester, [
      first.bottomLeft + const Offset(100, -40),
      first.bottomLeft + const Offset(100, -10),
      first.bottomLeft + const Offset(100, 20),
    ]);
    final [stroke] = lastEdit().add;
    final points = unpackPoints(stroke.points);
    expect(points.every((point) => point.y < first.bottom), isTrue);
    expect(stroke.docPage, 0);

    await draw(tester, [
      first.bottomLeft + const Offset(100, 6),
      first.bottomLeft + const Offset(200, 8),
    ]);
    expect(kit.applied(BridgeMutationKind.editDrawing), hasLength(1));
  });

  testWidgets('ink in view shows past a full page above', (tester) async {
    BridgeElement box(int page) => newElement(
      BridgeElementKind.shape,
      frame: const Rect.fromLTWH(100, 100, 80, 50),
      color: InkName.data1,
      width: 1,
      docPage: page,
    );
    await showPdf(
      tester,
      sizes: List.filled(6, const Size(595, 842)),
      ink: [box(2), box(2), box(3)],
    );
    kit.fake.readBudget = 2;
    final fourth = board(tester).sheets[3];
    await scrollBoard(tester, fourth.top + 1);
    expect(
      board(tester).elements.map((element) => element.docPage),
      contains(3),
    );
  });

  testWidgets('a tall page renders no taller than 4,096 px', (tester) async {
    await showPdf(tester, sizes: const [Size(100, 5000)]);
    expect(rendered, isNotEmpty);
    for (final (_, width) in rendered) {
      expect(width * 5000 / 100, lessThanOrEqualTo(4096));
    }
  });

  testWidgets('ink moved onto another page goes with it', (tester) async {
    await showPdf(
      tester,
      ink: [
        newElement(
          BridgeElementKind.shape,
          frame: const Rect.fromLTWH(100, 700, 80, 50),
          color: InkName.data1,
          width: 1,
        ),
      ],
    );
    await focusPdf(tester);
    final first = board(tester).sheets.first;
    final box = first.topLeft + const Offset(140, 725);
    await scrollBoard(tester, first.bottom - 220);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyV);
    await tester.pumpAndSettle();
    await draw(tester, [box, box + const Offset(1, 1)]);
    await draw(tester, [box, box + const Offset(0, 150)]);
    final edit = lastEdit();
    expect(edit.remove, ['ink 0']);
    final [moved] = edit.add;
    expect(moved.docPage, 1);
  });

  testWidgets('an image takes ink over itself', (tester) async {
    await kit.show(tester, [MediaPart('tram.png', tramPng)]);
    await settleImage(tester);
    expect(find.byKey(const Key('image ink')), findsOneWidget);
    await tester.tap(find.byKey(const Key('image ink')));
    await tester.pumpAndSettle();
    await draw(tester, [const Offset(5, 5), const Offset(30, 20)]);
    final [stroke] = lastEdit().add;
    expect(stroke.docPage, 0);
    expect(stroke.x, closeTo(5, 1));
  });

  testWidgets('a PDF over 100 MiB opens page by page, with no find', (
    tester,
  ) async {
    await showPdf(tester, bytes: Uint8List(maxShown + 1));
    expect(find.byKey(const Key('document')), findsOneWidget);
    expect(board(tester).sheets, hasLength(3));
    expect(kit.fake.attachmentReads, isEmpty, reason: 'never read whole');
    await hoverPdf(tester);
    expect(find.byKey(const Key('document find')), findsNothing);
    await focusPdf(tester);
    expect(find.byKey(const ValueKey('tool selectText')), findsNothing);
  });

  testWidgets('a PDF over 100 MiB takes no notes into a copy', (tester) async {
    final asked = <String>[];
    final chooser = MediaPlatform.saveLocation;
    addTearDown(() => MediaPlatform.saveLocation = chooser);
    MediaPlatform.saveLocation = (name) async {
      asked.add(name);
      return null;
    };
    await showPdf(
      tester,
      bytes: Uint8List(maxShown + 1),
      ink: [
        newElement(
          BridgeElementKind.note,
          frame: const Rect.fromLTWH(100, 100, 80, 50),
          color: InkName.data1,
          width: 1,
        ),
      ],
    );
    await hoverPdf(tester);
    await tester.tap(find.byKey(const Key('document save')));
    await tester.pumpAndSettle();
    expect(asked, isEmpty, reason: 'no location is asked for');
    expect(find.textContaining('cannot add notes'), findsOneWidget);
  });

  testWidgets(
    'the select text tool selects the text dragged over and copies it',
    (tester) async {
      final copied = recordClipboard(tester);
      final drags = <(Offset, Offset)>[];
      await showPdf(
        tester,
        selected: (index, from, to) async {
          drags.add((from, to));
          return const PdfText([Rect.fromLTWH(100, 100, 200, 20)], 'Lease');
        },
      );
      await focusPdf(tester);
      await tap(tester, find.byKey(const ValueKey('tool selectText')));
      final first = board(tester).sheets.first;
      await draw(tester, [
        first.topLeft + const Offset(100, 100),
        first.topLeft + const Offset(300, 120),
      ]);
      expect(drags.first.$1.dx, closeTo(100, 1));
      expect(drags.first.$1.dy, closeTo(742, 1), reason: 'in page points');
      expect(drags.last.$2.dx, closeTo(300, 1));
      expect(board(tester).pages!.selectedText, 'Lease');
      expect(board(tester).pages!.selected, hasLength(1));

      await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
      await tester.sendKeyEvent(LogicalKeyboardKey.keyC);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
      await tester.pumpAndSettle();
      expect(copied(), 'Lease');

      await tap(tester, find.byKey(const ValueKey('tool pen')));
      expect(board(tester).pages!.selected, isEmpty);
      expect(board(tester).pages!.selectedText, isEmpty);
    },
  );
}
