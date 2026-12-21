import 'package:flutter_test/flutter_test.dart';

import 'cases.dart';
import 'compare.dart';
import 'page.dart';
import 'worker.dart';

void conform(List<String> topics) {
  late AppWorker worker;
  setUpAll(() async => worker = await AppWorker.start());
  tearDownAll(() => worker.stop());
  final known = onScreen ? const <String, String>{} : knownDifferences();
  for (final topic in topics) {
    final expected = expectedOf(topic);
    for (final item in casesOf(topic)) {
      final name = '$topic ${item.name}';
      testWidgets(name, (tester) async {
        final found = await _compared(tester, worker, item, expected);
        final reason = known[name];
        if (reason == null && found.isNotEmpty) fail(found.join('\n'));
        if (reason != null && found.isEmpty) {
          fail('It matches Chromium now; take it out of $folder/known.txt.');
        }
      }, skip: !onScreen && item.options.containsKey('screen'));
    }
  }
}

Future<List<String>> _compared(
  WidgetTester tester,
  AppWorker worker,
  Case item,
  Map<String, List<Snapshot>> expected,
) async {
  final files = filesOf(item);
  final loaded = await tester.runAsync(
    () => worker.ask({'op': 'load', 'entry': 'app.ts', 'files': files}),
  );
  if (loaded!['status'] != 'loaded') return ['refused: $loaded'];
  final drawn = <Snapshot>[];
  for (final width in item.widths) {
    for (final dark in [false, if (item.options.containsKey('dark')) true]) {
      final page = CasePage(tester, worker, item, width, dark: dark);
      await page.open(files);
      if (page.refusal == null) {
        await page.settle();
        drawn.addAll(await page.snapshots());
      }
      await page.close();
      if (page.refusal case final refusal?) return ['refused: $refusal'];
    }
  }
  return differences(expected[item.name]!, drawn);
}
