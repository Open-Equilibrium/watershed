import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/css/css_layers.dart';

import 'css_conformance/live.dart';

const _tab = LogicalKeyboardKey.tab;
const _escape = LogicalKeyboardKey.escape;
const _css =
    '.page { height: 500px; } .a { width: 100px; height: 60px; padding: 0; }';
const _page =
    '<div className="page"><button className="out" '
    'onClick={() => modal.current.showModal()}>x</button>'
    '<div className="over"><dialog className="a" ref={modal}>'
    '<input className="one" type="text" /><button className="two">x</button>'
    '</dialog></div><button className="low">x</button></div>';

void main() {
  final apps = LiveApps()..start();

  testWidgets('a press on words of an element without a box reaches it', (
    tester,
  ) async {
    final app = await apps.open(
      tester,
      '<main><details className="more"><summary className="b"><span>open it</span></summary>xx</details>'
      '<form onSubmit={(event) => { event.preventDefault(); say("sent"); }}>'
      '<button className="c"><span>send it</span></button></form>'
      '<p className="d" onClick={(event) => say(event.target.id)}><span id="own">who</span></p>'
      '<p className="e" onClick={(event) => say(event.target.id)}><div><div id="inner">who</div></div></p>'
      '<p className="f"><div onClick={() => say("heard")}>who</div></p>'
      '<p className="said">{said}</p></main>',
      css: 'span, .f div, .e div { display: contents; } span { transition: all 1s; color: red; }',
    );
    await app.press('b');
    expect(app.prop('more', 'open'), isTrue);
    await app.press('c');
    expect(app.text('said'), 'sent');
    for (final (name, id) in [('d', 'own'), ('e', 'inner'), ('f', 'heard')]) {
      await app.tapAt(app.rect(app.box(name)).centerLeft + const Offset(5, 0));
      expect(app.text('said'), id);
    }
  });

  testWidgets('a modal dialog keeps focus and pointer inside', (tester) async {
    final app = await apps.open(tester, _page, css: _css);
    final input = app.page.input;
    bool focused(String name) => input.focusOf(app.box(name)).hasFocus;
    expect(input.scene.modal, isNotNull);
    expect(focused('one'), isFalse);
    await app.tapAt(app.rect(app.box('one')).topLeft + const Offset(5, 5));
    expect(focused('one'), isTrue);
    await app.keys([_tab]);
    expect(focused('two'), isTrue);
    await app.keys([_tab]);
    expect(focused('one'), isTrue);
    await tester.sendKeyDownEvent(.shiftLeft);
    await app.keys([_tab]);
    await tester.sendKeyUpEvent(.shiftLeft);
    expect(focused('two'), isTrue);
    expect(input.focusable(app.box('out')), isFalse);
    final hit = input.scene.hit(app.rect(app.box('out')).center);
    expect(hit?.tag, backdropTag);
    await app.tapAt(app.rect(app.box('out')).center);
    expect(app.prop('a', 'open'), isTrue);
    await app.keys([_escape]);
    expect(input.scene.modal, isNull);
    expect(input.focusable(app.box('out')), isTrue);
    await app.press('out');
    expect(focused('one'), isTrue);
    await app.keys([_escape]);
    expect(focused('out'), isTrue);
  });
}
