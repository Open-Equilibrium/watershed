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
  testWidgets('wrap around successive circles', (tester) async {
    final app = await apps.open(
      tester,
      '<div><div className="disc"/><p><span className="top">A</span><br/>B<br/>'
      '<span className="middle">C</span><br/>D<br/><span className="end">E</span></p><p><span className="disc"/><span className="inline">F</span></p></div>',
      css: '.disc { float:left; width:100px; height:100px; shape-outside:circle(50%); } p { font:20px/1 Ahem; margin:0; }',
    );
    final x = app.rect(app.box('disc')).left;
    for (final name in ['top', 'end', 'inline', 'middle']) {
      expect(
        app.rect(app.box(name)).left - x,
        closeTo(name == 'middle' ? 100 : 90, 1),
      );
    }
  });
}
