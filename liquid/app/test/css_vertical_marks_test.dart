import 'package:flutter_test/flutter_test.dart';

import 'css_conformance/live.dart';

void main() {
  final apps = LiveApps()..start();

  testWidgets('a number in a vertical sentence occupies one upright slot', (
    tester,
  ) async {
    final app = await apps.open(
      tester,
      '<p><span className="n">12</span><span className="plain">12</span></p>',
      css: 'p { writing-mode:vertical-rl; height:150px; font:20px/2 Ahem; } .n { text-combine-upright:all; }',
    );
    expect(app.rect(app.box('n')).height, closeTo(20, 1));
    expect(app.rect(app.box('plain')).height, closeTo(40, 1));
  });
}
