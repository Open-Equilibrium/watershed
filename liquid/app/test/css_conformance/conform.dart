import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/format.dart';

import 'cases.dart';
import 'compare.dart';
import 'page.dart';
import 'worker.dart';

void conform(List<String> topics) {
  late AppWorker worker;
  setUpAll(() async {
    clockIs24Hour = false;
    worker = await AppWorker.start();
  });
  tearDownAll(() => worker.stop());
  final listed =
      Platform.isLinux && !Platform.environment.containsKey('CSS_DIFFERENCES');
  final known = knownOnLinux([
    if (listed) ...File('$folder/known.txt').readAsLinesSync(),
  ]);
  for (final topic in topics) {
    final expected = expectedOf(topic);
    for (final item in casesOf(topic)) {
      final name = '$topic ${item.name}';
      testWidgets(name, (tester) async {
        final found = await _compared(tester, worker, item, expected);
        if (unlike(found, known[name] ?? const {}) case final fault?) {
          fail(fault);
        }
      }, skip: !onScreen && item.options.containsKey('screen'));
    }
  }
}

Future<List<Difference>> _compared(
  WidgetTester tester,
  AppWorker worker,
  Case item,
  Map<String, List<Snapshot>> expected,
) async {
  final files = filesOf(item);
  final loaded = await tester.runAsync(() => worker.load(files));
  List<Difference> refused(Object? reason) => [
    (kind: .elements, text: 'refused: $reason'),
  ];
  if (loaded!['status'] != 'loaded') return refused(loaded);
  final drawn = <Snapshot>[];
  for (final (:width, :scale, :dark) in item.screens) {
    final page = CasePage(
      tester,
      worker,
      item,
      width,
      dark: dark,
      scale: scale,
    );
    await page.open(files);
    if (page.refusal == null) {
      await page.settle();
      drawn.addAll(await page.snapshots());
    }
    await page.close();
    if (page.refusal case final refusal?) return refused(refusal);
  }
  return differences(expected[item.name]!, drawn);
}
