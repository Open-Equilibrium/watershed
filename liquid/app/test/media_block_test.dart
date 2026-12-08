import 'dart:async';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/media_block.dart';

import 'page_kit.dart';

void main() {
  final kit = PageKit(statusBar: true);
  final picked = <MediaSource>[];
  String? saveTo;

  setUp(() {
    picked.clear();
    saveTo = null;
    MediaPlatform.pickFiles = () async => [...picked];
    MediaPlatform.saveLocation = (_) async => saveTo;
    MediaPlatform.fileSize = (path) async => kit.fake.files[path]!.length;
  });

  List<BridgeBlockKind> kinds() => [
    for (final view in kit.fake.views[kit.page]!) view.kind,
  ];
  MediaSource file(String path, int size) {
    kit.fake.files[path] = Uint8List(size);
    return MediaSource.file(path.split('/').last, path, size);
  }

  Future<void> slash(WidgetTester tester, int index, String typed) async {
    await tester.tap(section(index));
    await tester.pump();
    await typeIn(tester, '/');
    await typeIn(tester, typed.substring(1));
  }

  Future<void> hover(WidgetTester tester, Finder finder) async {
    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    await mouse.addPointer(location: tester.getCenter(finder));
    addTearDown(mouse.removePointer);
    await tester.pump();
  }

  testWidgets('a file going in shows how much is in, then its Block', (
    tester,
  ) async {
    await kit.show(tester, [const TextPart('Intro'), const TextPart('')]);
    kit.fake.uploadGate = Completer<void>();
    picked.add(file('/Users/me/Tram ride.mov', 3 << 20));
    await slash(tester, 1, '/media');
    await key(tester, LogicalKeyboardKey.enter);
    await tester.pump();
    await tester.pump();
    expect(find.text('Tram ride.mov'), findsOneWidget);
    expect(find.text('2.1 MB of 3.1 MB'), findsOneWidget);
    expect(find.byType(LinearProgressIndicator), findsOneWidget);

    kit.fake.uploadGate!.complete();
    await tester.pumpAndSettle();
    expect(find.byType(LinearProgressIndicator), findsNothing);
    expect(find.text('3.1 MB · MOV'), findsOneWidget);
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
      saveTo = '/Users/me/Desktop/budget.pdf';
      await tester.tap(find.byKey(const Key('media save')));
      await tester.pumpAndSettle();
      expect(kit.fake.saved['/Users/me/Desktop/budget.pdf'], [1, 2, 3]);

      await tester.tap(find.byKey(const Key('media more')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('media Delete')));
      await tester.pumpAndSettle();
      expect(kinds(), [BridgeBlockKind.section, BridgeBlockKind.section]);
    },
  );
}
