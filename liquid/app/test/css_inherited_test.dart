import 'package:flutter/foundation.dart';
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

  testWidgets('words of an element without a box keep their place and hide', (
    tester,
  ) async {
    Future<Uint8List> shot(String css, [String flow = 'flex']) async {
      await apps.open(
        tester,
        pageOf(
          '<div className="flow">one<b className="part">two</b>three</div>',
        ),
        css:
            '$restyleCss .flow { display: $flow; gap: 5px; } .part { display: contents; } .part { $css }',
      );
      return pixelsOf(tester);
    }

    for (final flow in const ['flex', 'block']) {
      final plain = await shot('', flow);
      expect(listEquals(await shot('transition: all 1s', flow), plain), isTrue);
      final hidden = await shot('visibility: hidden', flow);
      expect(listEquals(hidden, plain), isFalse);
    }
  });

  testWidgets('words of an element without a box look like its other words', (
    tester,
  ) async {
    const look =
        'color: red; font-size: 20px; line-height: 30px; text-transform: uppercase;';
    Future<Uint8List> shot(String view, String display) async {
      await apps.open(
        tester,
        pageOf(view),
        css:
            '$restyleCss .flow { display: flex; } .part { display: $display; $look }',
      );
      return pixelsOf(tester);
    }

    const words = 'one <b className="part">two</b> three';
    for (final (view, like) in const [
      ('<div>$words</div>', '<div>$words</div>'),
      ('<div className="flow">$words</div>', '<div>$words</div>'),
    ]) {
      final there = await shot(view, 'contents');
      expect(listEquals(there, await shot(like, 'inline')), isTrue);
    }
  });

  testWidgets('only what inherits follows a transition, until it is cancelled', (
    tester,
  ) async {
    final app = await apps.open(
      tester,
      '<main className="page"><button className="go" onClick={() => say(said === "on" ? "on off" : said ? "" : "on")}>go</button>'
      '<div className={`veil \${said}`}><p className="words">words</p><p className="seen">words</p>'
      '<button className="unseen">x</button></div></main>',
      css:
          '$restyleCss $_more .veil { transition: visibility 1s linear; } .on { visibility: hidden; } .off { transition-property: opacity; }',
    );
    final scene = sceneOf(tester);
    List<bool> shown() => [
      for (final name in const ['words', 'seen', 'unseen'])
        scene
                .hit(app.rect(app.box(name)).centerLeft + const Offset(5, 0))
                ?.within(app.box(name)) ??
            false,
    ];
    Future<void> after(double time) async {
      scene.step(scene.now + time);
      await tester.pump();
    }

    await app.press('go');
    await after(0.25);
    expect(shown(), [true, true, false]);
    await app.press('go');
    expect(shown(), [false, true, false]);
    expect(inputOf(tester).focusable(app.box('unseen')), isFalse);
    await app.press('go');
    await app.press('go');
    await after(1.1);
    expect(shown(), [false, true, false]);
  });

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

    expect(await at(0.2), ('under, words, seen, field', true));
    expect(await at(0.5), ('under, seen', false));
    speech.dispose();
  });

  testWidgets('what is hidden stays hidden when its App draws anew', (
    tester,
  ) async {
    final item = (
      view: pageOf('<div className="move"><p>one <b>two</b></p>$bar</div>'),
      from: 'width: 200px',
      to: 'width: 200px; visibility: hidden',
    );
    final alone = await moving(apps, tester, item);
    final drawn = await moving(apps, tester, item, redrawn: true);
    for (final (at, pixels) in alone.indexed) {
      expect(listEquals(drawn[at], pixels), isTrue, reason: '$at');
    }
    expect(listEquals(alone[0], alone[1]), isFalse);
  });
}
