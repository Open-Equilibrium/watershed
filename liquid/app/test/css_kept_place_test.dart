import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/css/css_box.dart';
import 'package:liquid/src/workspace/css/css_view.dart';

import 'css_conformance/live.dart';

const _css =
    '.go { display: block; } .s { height: 40px; overflow: auto; } .long { height: 400px; }'
    ' .cols { columns: 2; } h4 { column-span: all; }'
    ' .m { opacity: 0; } .m2 { opacity: 1; transition: opacity 10s linear; }'
    ' @property --w { syntax: "<number>"; inherits: false; initial-value: 0; }'
    ' .v, .v2 { --w: 0; opacity: var(--w); transition: --w 10s linear; } .v2 { --w: 1; }';

typedef _Shape = ({String view, Map<int, String?> held});

const _shapes = <String, _Shape>{
  'a condition before it': (
    view: '{step % 2 === 1 && <X />}<T n="t" />',
    held: {1: 't', 2: 't'},
  ),
  'a condition before it in a fragment': (
    view: '<i /><>{step % 2 === 1 && <X />}<T n="t" /></>',
    held: {1: 't', 2: 't'},
  ),
  'a list before it': (
    view: '{["a", "b"].slice(step % 3).map((n) => <X key={n} />)}<T n="t" />',
    held: {1: 't', 2: 't', 3: 't'},
  ),
  'keyed rows': (
    view: '{[["a", "t"], ["new", "a", "t"], ["t"], ["t", "a"], ["a", "t"]][step].map((n) => <T key={n} n={n} />)}',
    held: {1: 't', 2: 't', 3: 't', 4: 't'},
  ),
  'rows without a key': (
    view: '{[["a", "t"], ["new", "a", "t"], ["t", "a"], ["a"]][step].map((n) => <T n={n} />)}',
    held: {1: 'a', 2: 'a', 3: null},
  ),
  'keyed groups of rows': (
    view: '{[["g", "h"], ["h", "g"], ["n", "h", "g"]][step].map((g) => <Fragment key={g}>{["a", "t"].map((n) => <T key={n} n={g === "h" ? n : g + n} />)}</Fragment>)}',
    held: {1: 't', 2: 't'},
  ),
  'inline words before a block': (
    view: '{step % 2 === 1 && <b>said</b>}<p>label</p><T n="t" />',
    held: {1: 't', 2: 't'},
  ),
  'keyed inline words before a block': (
    view: '{[step % 2 === 1 && <b key="b">said</b>, <p key="p">label</p>, <T key="t" n="t" />]}',
    held: {1: 't', 2: 't'},
  ),
  'plain text before a block': (
    view: '{step % 2 === 1 && "said"}<p>label</p><T n="t" />',
    held: {1: 't', 2: 't'},
  ),
  'a block that splits its line and leaves again': (
    view: '<b>said</b>{step % 2 === 1 && <p>label</p>}<T n="t" />',
    held: {1: 't', 2: 't'},
  ),
  'a keyed block that joins two lines when it leaves': (
    view: '{[<b key="b">said</b>, step % 2 === 0 && <p key="p">label</p>, <T key="t" n="t" />]}',
    held: {1: 't', 2: 't'},
  ),
  'a block in the inline element around it': (
    view: '<span>said{step % 2 === 1 && <p>label</p>}<T n="t" /></span>',
    held: {1: 't', 2: 't'},
  ),
  'a new group of columns before it': (
    view: '<div className="cols">{step % 2 === 1 && <b>said</b>}<h4>label</h4><T n="t" /></div>',
    held: {1: 't', 2: 't'},
  ),
  'another component in its place': (
    view: '{step % 2 === 1 ? <Other n="t" /> : <T n="t" />}',
    held: {1: null, 2: null},
  ),
  'another key in its place': (
    view: '<T key={step} n="t" />',
    held: {1: null, 2: null},
  ),
};

typedef _State = ({
  String made,
  Future<void> Function(LiveApp app, Box box) set,
  bool Function(LiveApp app, Box box) has,
});

_State _moving(String look, bool Function(Box box) runs) => (
  made:
      '{ const [lit, light] = useState(false); return <p id={n} className={lit ? "${look}2" : "$look"} onClick={() => light(true)}>x</p>; }',
  set: (app, box) async {
    app.page.input.press(box);
    await app.rest();
  },
  has: (_, box) => runs(box),
);

final _states = <String, _State>{
  'the keyboard, its text and its selection': (
    made: '<input id={n} defaultValue="word" />',
    set: (app, box) async {
      app.page.input.focusOf(box).requestFocus();
      await app.rest();
      app.tester.testTextInput.enterText('abword');
      await app.rest();
      app.page.input.texts[box.token]!.select(1, 3);
      await app.rest();
    },
    has: (app, box) {
      final field = app.page.input.texts[box.token];
      return app.page.input.focusOf(box).hasPrimaryFocus &&
          field!.words.contains('ab') &&
          (field.marks['from'], field.marks['to']) == (1, 3);
    },
  ),
  'how far it scrolled': (
    made: '<div id={n} className="s"><div className="long" /></div>',
    set: (app, box) async {
      app.page.input.scrolls.to(box, null, 30, smooth: false);
      await app.rest();
    },
    has: (app, box) => box.scroll.dy == 30,
  ),
  'an open <details>': (
    made: '<details id={n}><summary>more</summary>words</details>',
    set: (app, box) async {
      app.page.input.press(box.children.first);
      await app.rest();
    },
    has: (app, box) => box.props['open'] == true,
  ),
  'an open <select>': (
    made: '<select id={n}><option>one</option><option>two</option></select>',
    set: (app, box) async {
      app.page.input.focusOf(box).requestFocus();
      await app.tester.pump();
      app.page.input.openers[box.token]!();
      await app.rest();
    },
    has: (app, box) => find
        .descendant(
          of: find.byKey(ValueKey(('widget', box.token))),
          matching: find.text('two'),
        )
        .evaluate()
        .isNotEmpty,
  ),
  'a running transition': _moving('m', (box) => box.motion?.running ?? false),
  'a transition of a variable': _moving('v', (box) => box.glide != null),
};

Box? _named(WidgetTester tester, String id) => tester
    .state<CssViewState>(find.byType(CssOpening))
    .scene
    .root!
    .all
    .where((box) => box.props['id'] == id)
    .firstOrNull;

String _view(String made, String shape) =>
    'import { Fragment, useState } from "liquid:app";\n'
    'import "./styles.css";\n'
    'const T = ({ n }) => $made;\n'
    'const X = () => <T n="x" />;\n'
    'const Other = ({ n }) => $made;\n'
    'export default function View() {\n'
    '  const [step, go] = useState(0);\n'
    '  return <main><button id="go" className="go" onClick={() => go(step + 1)}>go</button><section>$shape</section></main>;\n'
    '}';

void main() {
  final apps = LiveApps()..start();
  for (final MapEntry(key: what, value: state) in _states.entries) {
    for (final MapEntry(key: where, value: shape) in _shapes.entries) {
      testWidgets('$what stays as in React with $where', (tester) async {
        final app = await apps.open(
          tester,
          _view(state.made, shape.view),
          css: _css,
        );
        await state.set(app, _named(tester, 't')!);
        expect(state.has(app, _named(tester, 't')!), isTrue);
        for (final MapEntry(key: step, value: held) in shape.held.entries) {
          app.page.input.press(_named(tester, 'go')!);
          await app.rest();
          expect(
            [
              for (final box
                  in tester
                      .state<CssViewState>(find.byType(CssOpening))
                      .scene
                      .root!
                      .all)
                if (box.props['id'] case final String id when id != 'go')
                  if (state.has(app, box)) id,
            ],
            [?held],
            reason: 'step $step',
          );
        }
        await tester.pumpWidget(const SizedBox());
      });
    }
  }
}
