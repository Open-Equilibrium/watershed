import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/theme/tokens.g.dart';

import 'focus_kit.dart';

void main() {
  testWidgets(
    'a loading row keeps its place, and shows a spinner and Loading… after the short delay',
    (tester) async {
      await pumpApp(tester, const Scaffold(body: LoadingRow()));
      expect(tester.getSize(find.byType(LoadingRow)).height, WsMetrics.rowMenu);
      expectNone(find.text('Loading…'));
      expectNone(find.byType(CircularProgressIndicator));

      await tester.pump(WsMetrics.motionPanel);
      expectOne(find.text('Loading…'));
      expectOne(find.byType(CircularProgressIndicator));
    },
  );
}
