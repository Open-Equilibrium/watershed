import 'dart:ffi';
import 'dart:io';

import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/css/css_limits.dart';
import 'package:liquid/src/workspace/css/css_view.dart';

import 'css_conformance/cases.dart';
import 'css_conformance/page.dart';
import 'css_conformance/worker.dart';

const _most = 5.0;
const _room = 1 << 30;
const _recorded = maxWork * 5 ~/ 4;

final _clock = DynamicLibrary.process()
    .lookupFunction<Long Function(), int Function()>('clock');

double _worked(AppWorker worker) => _clock() / 1e6 + worker.worked;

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
      final start = _worked(worker);
      final loaded = await tester.runAsync(() => worker.load(files));
      var recorded = 0;
      Object? refusal = loaded!['status'] == 'loaded' ? null : loaded;
      if (refusal == null) {
        final page = CasePage(tester, worker, item, 400, dark: false, scale: 1);
        await page.open(files);
        refusal = page.refusal;
        if (find.byType(CssView).evaluate().isNotEmpty) {
          await _drawn(tester);
          recorded = page.recorded;
        }
        await page.close();
      }
      final spent = _worked(worker) - start;
      final grown = ProcessInfo.currentRss - before;
      if (Platform.environment.containsKey('HOSTILE')) {
        stdout.writeln(
          '${item.name}: $spent s $recorded ${grown >> 20} MB $refusal',
        );
      }
      expect(end == 'drawn' ? refusal ?? end : '$refusal', contains(end));
      expect(spent, lessThan(_most));
      expect(recorded, lessThan(_recorded));
      expect(grown, lessThan(_room));
      expect(tester.takeException(), isNull);
    });
  }
}
