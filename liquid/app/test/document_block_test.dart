import 'dart:async';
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
import 'package:liquid/src/workspace/document_find.dart';
import 'package:liquid/src/workspace/media_block.dart';
import 'package:liquid/src/workspace/pdf_pages.dart';

import 'focus_kit.dart';
import 'core_kit.dart';
import 'shared_state.dart';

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
        .fromList(.filled(4 * 4, 255)),
        2,
        2,
        .rgba8888,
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
    giveBackAfterTest();
    PdfPages.opener = (_) async => document();
    PdfPages.rangedOpener = (_, _) async => document(byRange: true);
    await kit.show(tester, [
      const TextPart('The flat, signed:'),
      MediaPart('Rental agreement.pdf', bytes),
      const TextPart('Key handover at 15:00.'),
    ], pdfRenderer: true);
    if (ink.isNotEmpty) addInk(ink);
    await tester.pumpAndSettle();
  }

  Future<void> hoverPdf(WidgetTester tester) async {
    final mouse = await tester.createGesture(kind: .mouse);
    await mouse.addPointer(
      location: tester.getCenter(find.byKey(const Key('document'))),
    );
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
      tester.getTopLeft(find.byKey(const Key('whiteboard canvas'))) +
      board(tester).toView(at);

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
    await mouse.addPointer(
      location: tester.getCenter(find.byKey(const Key('document'))),
    );
    addTearDown(mouse.removePointer);
    await tester.pump();
    await tap(tester, find.byKey(const Key('document full screen')));
  }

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

  testWidgets('a PDF that fails to open is shown as its file, not as loading', (
    tester,
  ) async {
    giveBackAfterTest();
    PdfPages.opener = (_) async => throw PlatformException(code: 'boom');
    await kit.show(tester, [
      const TextPart('The flat, signed:'),
      const MediaPart('Rental agreement.pdf', [37, 80, 68, 70]),
    ], pdfRenderer: true);
    expectNone(find.byKey(const Key('document loading')));
    expectOne(find.textContaining('Liquid could not show'));
    expectOne(find.text('Rental agreement.pdf'));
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

  testWidgets('find steps through a document\'s matches and says where it is', (
    tester,
  ) async {
    await showPdf(
      tester,
      found: (query) async => [
        PdfMatch(0, const .fromLTWH(10, 10, 50, 10)),
        PdfMatch(2, const .fromLTWH(20, 30, 50, 10)),
      ],
    );
    await hoverPdf(tester);
    await tap(tester, find.byKey(const Key('document find')));
    await typeInto(
      tester,
      find.byKey(const Key('document find field')),
      'lease',
    );
    expectOne(find.text('1 of 2'));
    expect(board(tester).pages!.marks, hasLength(2));

    await tap(tester, find.byKey(const Key('document find next')));
    expectOne(find.text('2 of 2'));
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

  testWidgets('a PDF over 100 MiB takes no notes into a copy', (tester) async {
    final asked = <String>[];
    final (chooser, limit) = (MediaPlatform.saveLocation, maxShown);
    addTearDown(() => MediaPlatform.saveLocation = chooser);
    addTearDown(() => maxShown = limit);
    expect(limit, 100 << 20);
    maxShown = 1000;
    MediaPlatform.saveLocation = (name) async {
      asked.add(name);
      return null;
    };
    await showPdf(
      tester,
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
    expect(asked, isEmpty, reason: 'no location is asked for');
    expectOne(find.textContaining('cannot add notes'));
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
