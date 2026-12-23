import 'dart:io';

import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';

import 'css_conformance/cases.dart';
import 'css_conformance/page.dart';
import 'css_conformance/worker.dart';

const _most = Duration(seconds: 6);
const _room = 1 << 30;

Future<void> _drawn(WidgetTester tester) => tester.runAsync(() async {
  final page = tester.renderObject<RenderRepaintBoundary>(
    find.byKey(const Key('page')),
  );
  final image = await page.toImage();
  await image.toByteData();
  image.dispose();
});

void main() {
  late AppWorker worker;
  setUpAll(() async => worker = await AppWorker.start());
  tearDownAll(() => worker.stop());
  for (final item in casesIn('$folder/hostile.txt', 'hostile')) {
    testWidgets('${item.name} is refused or drawn within its bounds', (
      tester,
    ) async {
      final files = filesOf(item);
      final before = ProcessInfo.currentRss;
      final watch = Stopwatch()..start();
      final loaded = await tester.runAsync(
        () => worker.ask({'op': 'load', 'entry': 'app.ts', 'files': files}),
      );
      if (loaded!['status'] == 'loaded') {
        final page = CasePage(tester, worker, item, 400, dark: false, scale: 1);
        await page.open(files);
        if (page.refusal == null) await _drawn(tester);
        if (Platform.environment.containsKey('HOSTILE')) {
          stdout.writeln('${item.name}: ${watch.elapsed} ${page.refusal}');
        }
        await page.close();
      }
      expect(watch.elapsed, lessThan(_most));
      expect(ProcessInfo.currentRss - before, lessThan(_room));
      expect(tester.takeException(), isNull);
    });
  }
}
