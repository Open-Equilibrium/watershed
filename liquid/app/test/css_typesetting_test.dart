import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';

import 'css_conformance/live.dart';

void main() {
  final apps = LiveApps()..start();

  testWidgets('vertical number takes one slot', (tester) async {
    final app = await apps.open(
      tester,
      '<p><b><span className="n">12</span></b><span className="plain">12</span></p>',
      css: 'p { writing-mode:vertical-rl; height:150px; font:20px/2 Ahem; } b { text-combine-upright:all; letter-spacing:10px; }',
    );
    expect(app.rect(app.box('n')).height, closeTo(20, 1));
    expect(app.rect(app.box('plain')).height, closeTo(40, 1));
  });
  testWidgets('mark letters only', (tester) async {
    await apps.open(
      tester,
      '<p>A B。!</p>',
      css: 'p { margin:0; font:20px/3 Ahem; text-emphasis:filled sesame red; }',
    );
    final boundary = tester.renderObject<RenderRepaintBoundary>(
      find.byKey(const Key('page')),
    );
    final red = await tester.runAsync(() async {
      final image = await boundary.toImage();
      final data = (await image.toByteData())!;
      final slots = <int>{};
      for (var y = 0; y < 20; y++) {
        for (var x = 0; x < 100; x++) {
          final i = (y * image.width + x) * 4;
          if (data.getUint8(i) - data.getUint8(i + 1) > 80) slots.add(x ~/ 20);
        }
      }
      image.dispose();
      return slots;
    });
    expect(red, {0, 2});
  });
}
