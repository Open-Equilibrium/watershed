import 'dart:async';
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/media_block.dart';

import 'focus_kit.dart';
import 'core_kit.dart';
import 'shared_state.dart';

void main() {
  final kit = CoreKit(statusBar: true);
  final picked = <MediaSource>[];
  String? saveTo;

  setUp(() {
    picked.clear();
    saveTo = null;
    giveBackAfterTest();
    MediaPlatform.pickFiles = () async => [...picked];
    MediaPlatform.saveLocation = (_) async => saveTo;
    MediaPlatform.fileSize = (path) async => File(path).lengthSync();
  });

  List<BridgeBlockKind> kinds() => [for (final view in kit.views) view.kind];
  MediaSource file(String name, int size) =>
      .file(name, kit.core.file(name, Uint8List(size)), size);

  Future<void> slash(WidgetTester tester, int index, String typed) async {
    await tester.tap(section(index));
    await tester.pump();
    await typeIn(tester, '/');
    await typeIn(tester, typed.substring(1));
  }

  Future<void> hover(WidgetTester tester, Finder finder) async {
    final mouse = await tester.createGesture(kind: .mouse);
    await mouse.addPointer(location: tester.getCenter(finder));
    addTearDown(mouse.removePointer);
    await tester.pump();
  }

  testWidgets('a file going in shows how much is in, then its Block', (
    tester,
  ) async {
    await kit.show(tester, [const TextPart('Intro'), const TextPart('')]);
    final gate = kit.core.uploadGate = Completer<void>();
    picked.add(file('Tram ride.mov', 3 << 20));
    await slash(tester, 1, '/media');
    await key(tester, .enter);
    await tester.pump();
    await tester.pump();
    expectOne(find.text('Tram ride.mov'));
    expectOne(find.text('2.1 MB of 3.1 MB'));
    expectOne(find.byType(LinearProgressIndicator));

    gate.complete();
    await tester.pumpAndSettle();
    expectNone(find.byType(LinearProgressIndicator));
    expectOne(find.text('3.1 MB · MOV'));
  });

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
