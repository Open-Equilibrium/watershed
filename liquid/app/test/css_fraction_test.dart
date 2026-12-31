import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'css_conformance/live.dart';

void main() {
  final apps = LiveApps()..start();

  testWidgets('a stacked fraction is read and copied as a division', (
    tester,
  ) async {
    final app = await apps.open(
      tester,
      '<math display="block"><mfrac><mn className="top">3</mn>'
      '<mn className="bottom">8</mn></mfrac></math>',
      css: 'math { font:44px/1 Ahem; }',
    );
    final top = app.rect(app.box('top'));
    final bottom = app.rect(app.box('bottom'));
    expect(top.bottom, closeTo(bottom.top, 1));
    expect(top.center.dx, closeTo(bottom.center.dx, 1));
    expect(app.box('top').border.bottom, greaterThan(1));
    String? copied;
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      (call) async {
        if (call.method == 'Clipboard.setData') {
          copied = (call.arguments as Map)['text'] as String;
        }
        return null;
      },
    );
    await tester.tapAt(top.center, kind: .mouse);
    await tester.sendKeyDownEvent(.controlLeft);
    await tester.sendKeyEvent(.keyA);
    await tester.sendKeyEvent(.keyC);
    await tester.sendKeyUpEvent(.controlLeft);
    expect(copied, '3/8');
    expect(find.bySemanticsLabel('3/8'), findsOneWidget);
  });
}
