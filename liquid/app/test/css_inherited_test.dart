import 'package:flutter_test/flutter_test.dart';

import 'css_conformance/live.dart';
import 'css_restyle.dart';

const _more =
    ' .seen { visibility: visible; } .unseen { visibility: hidden; } .first { visibility: initial; }'
    ' .same { visibility: inherit; } .unset { visibility: unset; } .none { visibility: var(--none); }'
    ' .led::before { content: "led"; } .after::after { content: "end"; }'
    ' .own::before { content: "own"; visibility: visible; } .in { display: inline-block; } .through { display: contents; }'
    ' .fades { animation: fades 1s infinite paused; } @keyframes fades { from { opacity: 0.5; } to { opacity: 1; } }'
    ' .moves { animation: moves 1s infinite paused; } @keyframes moves { from, to { visibility: visible; } }';

const _ways =
    'plain words<p>words</p><p className="seen">seen</p><p className="unseen">unseen</p><p className="first">first</p>'
    '<p className="same">same</p><p className="unset">unset</p><p className="none">none</p>'
    '<p className="led">words</p><p className="own">words</p><p className="seen">a <b>b <i>c</i></b></p>'
    '<p>a <b className="after">b <i className="bar in" /><i className="seen">c</i></b></p>'
    '<p className="held"><b className="held">a<i className="loose">b</i></b></p>'
    '<div className="through seen">let <p>through</p></div><div className="through">let <p>through</p></div>'
    '<div className="cell">cell</div><div className="seen">$bar<p>words</p></div><div className="moves cell">$bar</div>'
    '<div className="fades">$bar</div><table>$table</table><input className="line" defaultValue="words" />'
    '<svg className="ink" width="20" height="20" viewBox="0 0 2 2"><rect width="1" height="1" fill="blue" /></svg>'
    '<svg className="ink" width="20" height="20" viewBox="0 0 2 2"><rect className="seen" width="1" height="1" fill="blue" /></svg>'
    '<ul><li>one</li><li>two</li></ul>';

void main() {
  final apps = LiveApps()..start();
  for (final (name, from, to) in const [
    ('rests visible', 'visibility: visible', 'visibility: hidden'),
    ('rests hidden', 'visibility: hidden', 'visibility: visible'),
    ('sets none itself', 'width: 200px', 'width: 200px; visibility: hidden'),
    (
      'has no box',
      'display: contents; visibility: visible',
      'display: contents; visibility: hidden',
    ),
  ]) {
    testWidgets('what is in a box that $name follows its visibility', (
      tester,
    ) async {
      await looksUnmoved(apps, tester, (
        view: pageOf('<div className="move">$_ways</div>'),
        from: from,
        to: to,
      ), more: _more);
    });
  }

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
          '$restyleCss $_more .loose { top: 0; } .move { animation: move 1s linear infinite; } .gone { animation: gone 1s linear infinite; }'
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
