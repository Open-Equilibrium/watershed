import 'dart:async';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/drawing.dart';
import 'package:liquid/src/rust/api/media.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/whiteboard/board.dart';
import 'package:liquid/src/whiteboard/board_controller.dart';
import 'package:liquid/src/whiteboard/ink_geometry.dart';
import 'package:liquid/src/workspace/document_find.dart';
import 'package:liquid/src/workspace/media_block.dart';
import 'package:liquid/src/workspace/pdf_pages.dart';

import 'fake_workspace.dart';
import 'focus_kit.dart';
import 'page_kit.dart';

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

  testWidgets('an image moved to another page keeps its picture', (
    tester,
  ) async {
    const media = BridgeMedia(
      name: 'Stamp.png',
      mediaType: 'image/png',
      attachment: 'stamp',
      size: 1,
    );
    await showPdf(
      tester,
      ink: [
        newElement(
          BridgeElementKind.image,
          frame: const Rect.fromLTWH(100, 100, 40, 30),
          color: InkName.text,
          width: 1,
          media: media,
        ),
      ],
    );
    final notes = board(tester);
    final second = notes.sheets[1].topLeft + const Offset(100, 100);
    await notes.edit(
      change: [
        changeOf(notes.elements.single, frame: second & const Size(40, 30)),
      ],
    );
    await tester.pumpAndSettle();
    final moved = kit.fake.whiteboards.values.single.elements.single;
    expect((moved.docPage, moved.media), (1, media));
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

  for (final autofocus in [true, false]) {
    testWidgets('the find bar respects autofocus=$autofocus', (tester) async {
      await pumpApp(
        tester,
        Scaffold(
          body: DocumentFind(
            label: '',
            autofocus: autofocus,
            onQuery: (_) {},
            onStep: (_) {},
            onClose: () {},
          ),
        ),
      );
      final bar = FocusManager.instance.primaryFocus?.context
          ?.findAncestorWidgetOfExactType<DocumentFind>();
      expect(bar != null, autofocus);
    });
  }
}
