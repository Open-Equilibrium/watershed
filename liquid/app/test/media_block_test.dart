import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/workspace.dart';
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
}
