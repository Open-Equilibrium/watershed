import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/css/css_box.dart';
import 'package:liquid/src/workspace/css/css_geometry.dart';
import 'package:liquid/src/workspace/css/css_layers.dart';

import 'css_conformance/live.dart';
import 'css_kit.dart';

const _tab = LogicalKeyboardKey.tab;
const _enter = LogicalKeyboardKey.enter;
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

  testWidgets('a summary opens and closes its details', (tester) async {
    final app = await apps.open(
      tester,
      '<details className="a"><summary className="b">x</summary>'
      '<p className="c">xx</p>xxx</details>',
    );
    bool shown() => app.text('a').contains('xxx');
    expect(shown(), isFalse);
    await app.tap(app.box('b'));
    expect((app.prop('a', 'open'), shown()), (true, true));
    await app.keys([_enter]);
    expect((app.prop('a', 'open'), shown()), (false, false));
  });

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

  testWidgets('words of an element without a box hide whenever it does', (
    tester,
  ) async {
    final app = await apps.open(
      tester,
      '<main><p>a<span>b<b className={said || "late"}><i className="over">x</i>word</b></span></p>'
      '<button className="next" onClick={() => say("dark")}>x</button></main>',
      css:
          'b { display: contents; } .over { position: absolute; } .dark { visibility: hidden; }'
          ' .late { animation: hide 1s; } @keyframes hide { from, to { visibility: hidden; } }',
    );
    final scene = app.page.input.scene;
    final seen = <bool>[];
    void look() => seen.add(
      scene.root!.all.singleWhere((box) => box.tag == wordsTag).visible,
    );
    look();
    scene.step(scene.now + 2);
    look();
    await app.press('next');
    look();
    expect(seen, [false, true, false]);
  });

  testWidgets('a modal dialog shows in a hidden box unless it inherits', (
    tester,
  ) async {
    for (final (around, own, shown) in const [
      ('visibility: hidden;', '', true),
      ('animation: hide 1s infinite;', '', true),
      ('animation: hide 1s infinite;', 'visibility: revert;', true),
      ('animation: hide 1s infinite;', 'visibility: inherit;', false),
      ('animation: hide 1s infinite;', 'visibility: unset;', false),
    ]) {
      final app = await apps.open(
        tester,
        _page,
        css:
            '$_css @keyframes hide { from, to { visibility: hidden; } }'
            ' .over { $around } .a { $own }',
      );
      final (:scene, :focusable) = (
        scene: app.page.input.scene,
        focusable: app.page.input.focusable,
      );
      scene.step(scene.now + 0.5);
      await tester.pump();
      final button = app.box('two');
      expect(
        (
          button.visible,
          focusable(button),
          scene.hit(app.rect(button).center) == button,
        ),
        (shown, shown, shown),
        reason: '$around $own',
      );
    }
  });

  testWidgets('what a closed details held does not glide when it opens', (
    tester,
  ) async {
    final app = await apps.open(
      tester,
      '<div><details><summary className="b">x</summary>'
      '<p className="c">xx</p></details><p className="go" onClick={() => say("yy")}>x{said}</p></div>',
      css:
          '@property --w { syntax: "<number>"; inherits: false; initial-value: 0; }'
          ' .c { opacity: var(--w); } details[open] > .c { --w: 1; transition: --w 1s linear; }',
    );
    await app.tap(app.box('b'));
    double seen() => app.box('c').style.n('opacity');
    expect(seen(), 1);
    await app.press('go');
    expect(seen(), 1);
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

  testWidgets('screen readers hear only an open modal dialog', (tester) async {
    final handle = tester.ensureSemantics();
    final app = await apps.open(
      tester,
      '<div><p>behind</p><dialog className="a" ref={modal}><p>inside</p>'
      '<button className="b" onClick={() => modal.current.close()}>shut</button>'
      '</dialog></div>',
    );
    expect(find.bySemanticsLabel('inside'), findsOneWidget);
    expect(find.bySemanticsLabel('behind'), findsNothing);
    await app.tap(app.box('b'));
    expect(app.page.input.scene.modal, isNull);
    expect(find.bySemanticsLabel('inside'), findsNothing);
    expect(find.bySemanticsLabel('behind'), findsOneWidget);
    handle.dispose();
  });

  testWidgets('a short App grows for its dialog and stays in its area', (
    tester,
  ) async {
    final kit = CssKit(tester);
    const styles = [
      {'display': 'block', 'height': 40},
      {'display': 'block', 'position': 'fixed', 'height': 200, 'width': 100},
      {'display': 'block', 'position': 'fixed', 'height': 9000, 'width': 100},
      {'display': 'block', 'background-color': '#ff0000ff'},
    ];
    Map<String, Object?> page(int style) => el('html', 0, 0, [
      el('dialog', 1, style, [], {'modal': 1})..['bd'] = 3,
    ]);
    await kit.show(el('html', 0, 0), styles);
    double height() => kit.state.scene.tall;
    expect(height(), 40);
    kit.answer(page(1), styles);
    await tester.pump();
    expect(height(), 248);
    kit.answer(page(2), styles);
    await tester.pump();
    expect(height(), kit.state.scene.view);
    expect('${tester.takeException()}', contains('overflowed'));
    kit.answer(el('html', 0, 0), styles);
    await tester.pump();
    expect(height(), 40);
  });

  testWidgets('fixed and sticky parts follow the window over an App', (
    tester,
  ) async {
    final kit = CssKit(tester);
    Map<String, Object?> pinned(String side) => {
      'display': 'block',
      'position': 'fixed',
      side: 0,
      'height': 20,
      'width': 100,
    };
    final styles = [
      {'display': 'block'},
      {'display': 'block', 'height': 3000},
      pinned('top'),
      pinned('bottom'),
      {...pinned('bottom'), 'position': 'sticky'},
      {'display': 'block', 'height': 40},
    ];
    await kit.show(
      el('html', 0, 0, [
        el('main', 1, 1),
        el('header', 2, 2),
        el('footer', 3, 3),
        el('aside', 4, 4),
      ]),
      styles,
    );
    expect('${tester.takeException()}', contains('overflowed'));
    final scene = kit.state.scene;
    double top(String tag) {
      final root = scene.root!;
      final box = root.all.firstWhere((box) => box.tag == tag);
      return placed(root, box, box.rect).top;
    }

    List<double> tops() => [
      for (final tag in ['header', 'footer', 'aside']) top(tag),
    ];
    final last = scene.view - 20;
    expect(tops(), [0, last, last]);
    scene.from = 500;
    expect(tops(), [500, 500 + last, 500 + last]);
    scene.from = -200;
    expect(tops(), [0, last - 200, last - 200]);
    scene.from = 9000;
    expect(tops(), [3000, 3000, 3000]);
    scene.from = 0;
    kit.answer(
      el('html', 0, 0, [el('main', 1, 5), el('footer', 3, 3)]),
      styles,
    );
    await tester.pump();
    tester.takeException();
    expect((scene.tall, top('footer')), (scene.view, last));
  });
}
