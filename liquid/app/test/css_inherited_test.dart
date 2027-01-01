import 'package:flutter_test/flutter_test.dart';

import 'css_conformance/live.dart';
import 'css_restyle.dart';

void main() {
  final apps = LiveApps()..start();
  testWidgets('a screen reader and a press follow what is hidden for now', (
    tester,
  ) async {
    final speech = tester.ensureSemantics();
    final app = await apps.open(
      tester,
      '<main className="page"><p className="under">under</p><div className="move">words<p className="seen">seen</p>'
      '<svg className="loose" width="20" height="20"><rect className="shape" width="20" height="20" /></svg></div>'
      '<div className="gone"><input className="seen" aria-label="field" /></div></main>',
      css:
          '$restyleCss .seen { visibility: visible; } .loose { top: 0; } .move { animation: move 1s linear infinite; } .gone { animation: gone 1s linear infinite; }'
          ' @keyframes move { 0%, 30% { visibility: visible; } 31%, 100% { visibility: hidden; } }'
          ' @keyframes gone { 0%, 30% { display: block; } 31%, 100% { display: none; } }',
    );
    final scene = sceneOf(tester);
    final start = scene.now;
    Future<(String, bool)> at(double time) async {
      scene.step(start + time);
      await tester.pump();
      await tester.pump();
      final said = tester.semantics.simulatedAccessibilityTraversal();
      return (
        said.map((node) => node.label).join(', '),
        scene.hit(const Offset(5, 5)) == app.box('shape'),
      );
    }

    expect(await at(0.2), ('App, under, words, seen, field', true));
    expect(await at(0.5), ('App, under, seen', false));
    speech.dispose();
  });
}
