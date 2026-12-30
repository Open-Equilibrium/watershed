import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/browser_mini_player.dart';

import 'focus_kit.dart';

void main() {
  late int docks;
  late int closes;

  Future<void> show(WidgetTester tester) async {
    await tester.binding.setSurfaceSize(const Size(900, 700));
    docks = 0;
    closes = 0;
    await pumpApp(
      tester,
      Scaffold(
        body: Stack(
          children: [
            BrowserMiniPlayer(
              view: const SizedBox.expand(),
              onDock: () => docks++,
              onClose: () => closes++,
            ),
          ],
        ),
      ),
    );
  }

  Rect frame(WidgetTester tester) =>
      tester.getRect(find.byKey(const Key('browser mini player')));

  testWidgets('the floating preview starts at 320 by 320 in the '
      'bottom-right corner and docks or closes', (tester) async {
    await show(tester);
    expect(
      frame(tester),
      const Rect.fromLTWH(900 - 12 - 320, 700 - 12 - 320, 320, 320),
    );
    await tap(tester, find.byTooltip('Open preview in right panel'));
    expect(docks, 1);
    await tap(tester, find.byTooltip('Close floating preview'));
    expect(closes, 1);
  });

  testWidgets('the floating preview moves by its handle and resizes no '
      'smaller than 240 by 150', (tester) async {
    await show(tester);
    await tester.drag(
      find.byKey(const Key('browser mini player move')),
      const Offset(-200, -100),
    );
    await tester.pumpAndSettle();
    expect(
      frame(tester).topLeft,
      const Offset(900 - 12 - 320 - 200, 700 - 12 - 320 - 100),
    );
    await tester.drag(
      find.byKey(const Key('browser mini player resize southeast')),
      const Offset(-500, -500),
    );
    await tester.pumpAndSettle();
    expect(frame(tester).size, const Size(240, 150));
  });
}
