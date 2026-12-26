import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/diff/stacked_diff.dart';

import 'focus_kit.dart';

Future<void> tabToFiles(WidgetTester tester) async {
  for (
    var tabs = 0;
    tabs < 40 && FocusManager.instance.primaryFocus?.debugLabel != 'files';
    tabs++
  ) {
    await key(tester, .tab);
  }
}

Finder headerOf(String path) => find.widgetWithText(DiffHeader, path);

void expectAnnounced(WidgetTester tester, String path) => expect(
  tester.getSemantics(headerOf(path)),
  isSemantics(isSelected: true, isLiveRegion: true),
);

List<String> ringedHeaders(WidgetTester tester) => [
  for (final header in tester.widgetList<DiffHeader>(find.byType(DiffHeader)))
    if (tester
        .widgetList<FocusRing>(
          inside(find.byWidget(header), find.byType(FocusRing)),
        )
        .any((ring) => ring.shown))
      header.change.path,
];
