import 'dart:convert';
import 'dart:io';
import 'dart:ui' as ui;

import 'package:desktop_drop/desktop_drop.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/rust/api/drawing.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/whiteboard/board.dart';
import 'package:liquid/src/whiteboard/ink_geometry.dart';
import 'package:liquid/src/workspace/media_block.dart';

import 'focus_kit.dart';
import 'core_kit.dart';

void main() {
  final kit = CoreKit(statusBar: true);
  final picked = <MediaSource>[];
  String? saveTo;

  setUp(() {
    picked.clear();
    saveTo = null;
    MediaPlatform.pickFiles = () async => [...picked];
    MediaPlatform.saveLocation = (_) async => saveTo;
    MediaPlatform.fileSize = (path) async => File(path).lengthSync();
  });

  List<BridgeBlockKind> kinds() => [for (final view in kit.views) view.kind];

  testWidgets('typing below the last whiteboard creates a paragraph', (
    tester,
  ) async {
    await kit.show(tester, const [WhiteboardPart()]);
    await tester.ensureVisible(keyed('whiteboard'));
    await tester.pumpAndSettle();
    await tapAt(
      tester,
      tester.getBottomLeft(keyed('whiteboard')) + const Offset(60, 16),
    );
    await typeIn(tester, 'After');
    expect(kit.texts, ['After']);
  });

  testWidgets('a drop below the last whiteboard adds a file after it', (
    tester,
  ) async {
    await kit.show(tester, const [WhiteboardPart()]);
    final tail = keyed('page end');
    await tester.ensureVisible(tail);
    await tester.pumpAndSettle();
    final zone = find
        .ancestor(
          of: tail,
          matching: find.byWidgetPredicate((w) => w is DropTarget && w.enable),
        )
        .first;
    final file = File(kit.core.file('notes.txt'))..writeAsStringSync('Notes');
    tester.widget<DropTarget>(zone).onDragDone!(
      DropDoneDetails(
        files: [DropItemFile(file.path)],
        localPosition: Offset.zero,
        globalPosition: tester.getTopLeft(tail),
      ),
    );
    await answer(
      tester,
      'The file',
      () => kinds().contains(BridgeBlockKind.media),
    );
    expect(kinds(), [BridgeBlockKind.whiteboard, BridgeBlockKind.media]);
  });

  testWidgets('a file dropped above a blank Section preserves it', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart(''), TextPart('After')]);
    final file = File(kit.core.file('notes.txt'))..writeAsStringSync('Notes');
    final zone = find
        .ancestor(of: section(0), matching: find.byType(DropTarget))
        .first;
    tester.widget<DropTarget>(zone).onDragDone!(
      DropDoneDetails(
        files: [DropItemFile(file.path)],
        localPosition: Offset.zero,
        globalPosition: tester.getTopLeft(zone),
      ),
    );
    await answer(
      tester,
      'The file',
      () => kinds().contains(BridgeBlockKind.media),
    );
    expect(kinds(), [
      BridgeBlockKind.media,
      BridgeBlockKind.section,
      BridgeBlockKind.section,
    ]);
    await kit.workspace.undo();
    await tester.pumpAndSettle();
    expect(kinds(), [BridgeBlockKind.section, BridgeBlockKind.section]);
  });

  Future<void> hover(WidgetTester tester, Finder finder) async {
    final mouse = await tester.createGesture(kind: .mouse);
    await mouse.addPointer(location: tester.getCenter(finder));
    addTearDown(mouse.removePointer);
    await tester.pump();
  }

  testWidgets(
    'Save as… writes a copy where the person chose; Delete removes it',
    (tester) async {
      await kit.show(tester, [
        const TextPart('Intro'),
        const MediaPart('Lisbon trip budget.pdf', [1, 2, 3]),
        const TextPart('After'),
      ]);
      await hover(tester, find.text('Lisbon trip budget.pdf'));
      final copy = saveTo = kit.core.file('budget.pdf');
      await tap(tester, find.byKey(const Key('media save')));
      expect(File(copy).readAsBytesSync(), [1, 2, 3]);

      await tap(tester, find.byKey(const Key('media more')));
      await tap(tester, find.byKey(const ValueKey('media Delete')));
      expect(kinds(), [BridgeBlockKind.section]);
      expect(kit.texts, ['Intro', 'After']);
    },
  );

  Future<void> saveInked(WidgetTester tester, String name, String bytes) async {
    await kit.show(tester, [MediaPart(name, base64Decode(bytes))]);
    const ink = [InkPoint(5, 15), InkPoint(35, 15)];
    kit.change(
      mutation(
        .editDrawing,
        page: kit.page,
        block: kit.blockAt(0),
        drawing: BridgeDrawingEdit(
          add: [
            newElement(
              .stroke,
              frame: pointsBounds(ink),
              color: '#ff0000',
              width: 2,
              points: packPoints(ink),
            ),
          ],
          change: const [],
          remove: const [],
        ),
      ),
    );
    final shown = find.byKey(const Key('media image'));
    await answer(tester, 'The picture', () => shown.evaluate().isNotEmpty);
    await tester.pumpAndSettle();
    await hover(tester, shown);
    final save = find.byKey(const Key('media save'));
    tester.widget<LiquidIconButton>(save).onPressed!();
  }

  testWidgets('Save as… writes the ink on a picture into its copy', (
    tester,
  ) async {
    final asked = <String>[];
    late final String copy;
    late final RandomAccessFile original;
    MediaPlatform.saveLocation = (name) async {
      asked.add(name);
      copy = kit.core.file('copy.png', [42]);
      original = File(copy).openSync();
      addTearDown(original.closeSync);
      return copy;
    };
    await saveInked(
      tester,
      'Shelf.jpg',
      'iVBORw0KGgoAAAANSUhEUgAAACgAAAAeCAIAAADRv8uKAAAAK0lEQVR4nO3NMQ0AAAgDsMlBNnKQhQw4mvRvputExGKxWCwWi8VisVj8N158a1NqSEcsCQAAAABJRU5ErkJggg==',
    );
    await answer(
      tester,
      'The copy',
      () =>
          asked.isNotEmpty &&
          File(copy).existsSync() &&
          File(copy).lengthSync() > 1,
    );
    expect(asked, ['Shelf.png']);
    expect(original.readSync(2), [42]);
    final (size, pixel) = (await tester.runAsync(() async {
      final codec = await ui.instantiateImageCodec(
        await File(copy).readAsBytes(),
      );
      final image = (await codec.getNextFrame()).image;
      final pixels = (await image.toByteData())!;
      return (
        (image.width, image.height),
        pixels.getUint32((15 * image.width + 20) * 4),
      );
    }))!;
    expect(size, (40, 30));
    expect(pixel, 0xFF0000FF);
  });

  testWidgets('a picture too large to draw on is saved as it is, and says so', (
    tester,
  ) async {
    final asked = <String>[];
    MediaPlatform.saveLocation = (name) async {
      asked.add(name);
      return null;
    };
    await saveInked(
      tester,
      'Plan.png',
      'iVBORw0KGgoAAAANSUhEUgAAQmgAAAABAQAAAACUuHawAAAAGUlEQVR42mP4PwpGwSgYBaNgFIyCUUAJAABOrEUsvE/s+QAAAABJRU5ErkJggg==',
    );
    await answer(tester, 'The question', () => asked.isNotEmpty);
    await tester.pump();
    expect(asked, ['Plan.png']);
    expectOne(find.textContaining('what is drawn on it'));
  });
}
