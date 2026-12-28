import 'package:flutter/foundation.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/css/css_view.dart';

import 'css_conformance/live.dart';

const _css =
    'main { font: 20px/1 Ahem; } p, svg { display: block; margin: 0; }'
    ' .gone { visibility: hidden; } .seen { visibility: visible; } .none { display: none; }';

Future<Uint8List> _pixels(WidgetTester tester) async {
  final page = tester.renderObject<RenderRepaintBoundary>(
    find.byKey(const Key('page')),
  );
  final pixels = await tester.runAsync(() async {
    final image = await page.toImage();
    final bytes = await image.toByteData();
    image.dispose();
    return bytes!.buffer.asUint8List();
  });
  return pixels!;
}

void main() {
  final apps = LiveApps()..start();

  testWidgets('a screen reader hears what is seen, and only that', (
    tester,
  ) async {
    final speech = tester.ensureSemantics();
    await apps.open(
      tester,
      '<main><div className="gone" aria-label="box">lost<p className="seen">kept</p></div>'
      '<p>one <b className="gone">two <i className="seen">three</i></b><b aria-hidden="true">four</b></p>'
      '<button onClick={() => {}}>go<b className="gone">stop</b></button>'
      '<div aria-hidden="true"><input aria-label="field" /></div></main>',
      css: _css,
    );
    expect(
      tester.semantics.simulatedAccessibilityTraversal().map(
        (node) => node.label.replaceAll(RegExp(' +'), ' '),
      ),
      ['kept', 'one three', 'go'],
    );
    speech.dispose();
  });

  testWidgets('an unseen shape takes no press and no focus', (tester) async {
    final app = await apps.open(
      tester,
      '<main><svg className="frame" width="60" height="60"><defs><rect className="kept" tabIndex={0} /></defs><rect className="back" tabIndex={0} width="60" height="60" />'
      '<g className="gone"><rect width="20" height="20" /><text x="20" y="20">x</text>'
      '<rect className="top seen" x="40" width="20" height="20" /></g>'
      '<g className="none"><rect className="erase" tabIndex={0} y="20" width="60" height="20" /></g></svg></main>',
      css: _css,
    );
    final CssViewState(:scene, :input) = tester.state(find.byType(CssOpening));
    final (back, top) = (app.box('back'), app.box('top'));
    final corner = app.rect(app.box('frame')).topLeft;
    expect(
      [
        for (final at in const [
          Offset(10, 10),
          Offset(30, 10),
          Offset(50, 10),
          Offset(10, 30),
        ])
          scene.hit(corner + at),
      ],
      [back, back, top, back],
    );
    expect(
      [
        for (final name in const ['back', 'erase', 'kept'])
          input.focusable(app.box(name)),
      ],
      [true, false, false],
    );
  });

  testWidgets('a seen shape in an unseen drawing is drawn', (tester) async {
    Future<Uint8List> drawn(String drawing, String shape) async {
      await apps.open(
        tester,
        '<main><svg className="$drawing" width="40" height="40"><rect className="$shape" width="40" height="40" fill="red" /></svg></main>',
        css: _css,
      );
      return _pixels(tester);
    }

    final plain = await drawn('seen', 'seen');
    expect(listEquals(await drawn('gone', 'seen'), plain), isTrue);
    expect(listEquals(await drawn('gone', ''), plain), isFalse);
  });

  testWidgets('a button that fades from view can no longer be pressed', (
    tester,
  ) async {
    final app = await apps.open(
      tester,
      '<main><button className="go" onClick={() => say("hide")}>go</button><p className="told">{said}</p>'
      '<button className="fades" style={{visibility: said ? "hidden" : "visible"}} onClick={() => say("pressed")}>x</button></main>',
      css: '$_css .fades { transition: visibility 1s linear; }',
    );
    final state = tester.state<CssViewState>(find.byType(CssOpening));
    final focus = state.input.focusOf(app.box('fades'));
    await app.press('go');
    focus.requestFocus();
    await tester.pump();
    expect(focus.hasPrimaryFocus, isTrue);
    state.scene.step(state.scene.now + 1.1);
    await tester.pump();
    await tester.pump();
    expect(focus.hasPrimaryFocus, isFalse);
    await app.keys([LogicalKeyboardKey.enter]);
    expect(app.text('told'), 'hide');
  });

  for (final (upper, inside) in const [('full', '<b>Erase</b>'), ('led', '')]) {
    testWidgets('a press runs what is seen while a $upper button hides', (
      tester,
    ) async {
      final app = await apps.open(
        tester,
        '<main className={said && "on"}><button className="go" onClick={() => say("on")}>go</button><p className="told">{said}</p>'
        '<button className="keep" onClick={() => say(said + " Keep")}>Keep</button>'
        '<button className="erase $upper" onClick={() => say(said + " Erase")}>$inside</button></main>',
        css:
            '$_css main { height: 80px; } .keep, .erase { position: absolute; top: 40px; left: 0; width: 120px; height: 40px; background: none; border: 0; font: inherit; color: green; }'
            ' .erase { color: red; transition: visibility 1s linear; } .on .erase { visibility: hidden; } .led::before { content: "Erase"; }',
      );
      final scene = tester.state<CssViewState>(find.byType(CssOpening)).scene;
      await app.press('go');
      final seen = ['on'];
      for (final time in const [0.25, 0.85]) {
        scene.step(scene.now + time);
        await tester.pump();
        final pixels = await _pixels(tester);
        final red = [
          for (var at = 0; at < pixels.length; at += 4)
            pixels[at] > 200 && pixels[at + 1] < 50,
        ].contains(true);
        seen.add(red ? 'Erase' : 'Keep');
        await app.press('keep');
      }
      expect(app.text('told'), seen.join(' '));
      expect(seen.last, 'Keep');
    });
  }
}
