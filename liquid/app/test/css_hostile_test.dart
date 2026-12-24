import 'dart:io';

import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/css/css_view.dart';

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
    final end = item.options['end']!;
    testWidgets('${item.name} ends within its bounds with $end', (
      tester,
    ) async {
      final files = filesOf(item);
      final before = ProcessInfo.currentRss;
      final watch = Stopwatch()..start();
      final loaded = await tester.runAsync(
        () => worker.ask({'op': 'load', 'entry': 'app.ts', 'files': files}),
      );
      Object? refusal = loaded!['status'] == 'loaded' ? null : loaded;
      if (refusal == null) {
        final page = CasePage(tester, worker, item, 400, dark: false, scale: 1);
        await page.open(files);
        refusal = page.refusal;
        if (find.byType(CssView).evaluate().isNotEmpty) await _drawn(tester);
        await page.close();
      }
      final (spent, grown) = (watch.elapsed, ProcessInfo.currentRss - before);
      if (Platform.environment.containsKey('HOSTILE')) {
        stdout.writeln('${item.name}: $spent ${grown >> 20} MB $refusal');
      }
      expect(end == 'drawn' ? refusal ?? end : '$refusal', contains(end));
      expect(spent, lessThan(_most));
      expect(grown, lessThan(_room));
      expect(tester.takeException(), isNull);
    });
  }
}
