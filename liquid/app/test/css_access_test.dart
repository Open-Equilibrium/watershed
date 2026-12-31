import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/css/css_view.dart';

import 'css_conformance/live.dart';

const _tab = LogicalKeyboardKey.tab;

void main() {
  final apps = LiveApps()..start();
  const mac = TargetPlatformVariant(<TargetPlatform>{.macOS});

  testWidgets(
    'the keyboard goes through an App in its own order and works '
    'its controls',
    variant: mac,
    (tester) async {
      final app = await apps.open(
        tester,
        '<main><button className="a">x</button>'
        '<input className="b" tabIndex={1} defaultValue="${'x' * 40}" />'
        '<button className="c" tabIndex={-1}>x</button>'
        '<details className="d"><summary className="e">x</summary>x</details>'
        '<input className="f" type="checkbox" />'
        '<input className="g" type="date" readOnly={true} defaultValue="2024-01-01" /></main>',
        css: 'main { display: flex; } .a { order: 9; } .b { width: 100px; font: 20px Ahem; }',
      );
      final input = app.page.input;
      final line = tester.widget<TextField>(find.byType(TextField).first);
      String focused() => 'abcdefg'
          .split('')
          .where((name) => input.focusOf(app.box(name)).hasFocus)
          .join();
      for (final (from, key, to, opened) in [
        ('', _tab, 'b', false),
        ('', _tab, 'a', false),
        ('', _tab, 'e', false),
        ('', LogicalKeyboardKey.enter, 'e', true),
        ('', LogicalKeyboardKey.space, 'e', false),
        ('', _tab, 'f', false),
        ('c', _tab, 'e', false),
      ]) {
        if (from != '') input.focusOf(app.box(from)).requestFocus();
        await tester.pump();
        await app.keys([key]);
        expect(focused(), contains(to), reason: '$from ${key.keyLabel}');
        expect(app.prop('d', 'open') == true, opened, reason: key.keyLabel);
      }
      await app.press('b');
      line.scrollController!.jumpTo(300);
      await app.press('f');
      expect(focused(), 'f');
      expect(line.scrollController!.offset, 0);
      await app.tap(app.parts('g', '-webkit-datetime-edit-day-field').first);
      await app.keys([LogicalKeyboardKey.arrowUp]);
      expect(app.value('g'), '2024-01-01');
    },
  );

  testWidgets('a screen reader hears columns one after the other', (
    tester,
  ) async {
    final outer = ScrollController();
    addTearDown(outer.dispose);
    await apps.open(
      tester,
      '<main>{[0, 1].map((side) => <div key={side}><p>Top {side}</p>'
      '<p>End {side}</p></div>)}</main>',
      css:
          'main { display: grid; grid-template-columns: 1fr 1fr; } '
          'p { margin: 0 0 800px; }',
      around: _within(outer),
    );
    final nodes = tester.semantics.simulatedAccessibilityTraversal();
    expect(nodes.map((node) => node.label).skip(1), [
      'Top 0',
      'End 0',
      'Top 1',
      'End 1',
    ]);
  });

  testWidgets('a screen reader hears an open dialog alone, then the whole App '
      'in reading order', (tester) async {
    final (speech, outer) = (tester.ensureSemantics(), ScrollController());
    addTearDown(outer.dispose);
    final app = await apps.open(
      tester,
      '<main><h1>Title</h1><div tabIndex={0} aria-label="Board"><p>Inside</p></div>'
      '<button onClick={() => say("x")}>Go</button><p>After</p>'
      '<svg width="9" height="9"><title>Sales</title></svg>'
      '<table><tbody><tr><th>Name</th><th>Age</th></tr><tr><th>Ada</th><td>36</td></tr></tbody></table>'
      '<p className="cut">${'some words ' * 9}<button className="in" aria-label="Cut" /></p>'
      '<div className="gap" /><p>Far below</p>'
      '<dialog ref={modal}><p>Only</p><button className="shut" onClick={() => modal.current.close()}>Shut</button></dialog></main>',
      css: 'svg { display: block; } .gap { height: 4000px; } .cut { width: 90px; line-clamp: 2; -webkit-line-clamp: 2; display: -webkit-box; -webkit-box-orient: vertical; overflow: hidden; }',
      around: _within(outer),
    );
    List<String> heard() => [
      for (final node in tester.semantics.simulatedAccessibilityTraversal())
        if (node.label != '') node.label,
    ];
    expect(heard(), ['App', 'Only', 'Shut']);
    await app.press('shut');
    expect(
      heard().join('|'),
      'App|Title|Board|Inside|Go|After|Sales|table, 2 rows, 2 columns|Name|Age|Ada|Age, 36|${('some words ' * 9).trim()}|Cut|Far below',
    );
    final cut = app.rect(app.box('cut'));
    final button = tester
        .getRect(find.bySemanticsLabel('Cut'))
        .shift(-tester.getTopLeft(find.byType(CssView)));
    expect(cut.expandToInclude(button), cut);
    speech.dispose();
  });
}

Widget Function(Widget) _within(ScrollController outer) =>
    (app) => SingleChildScrollView(controller: outer, child: app);
