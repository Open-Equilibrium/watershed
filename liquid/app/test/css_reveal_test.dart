import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'css_conformance/live.dart';

const _css = '''
main { position: relative; height: 3000px; }
button, input { position: absolute; left: 0; width: 100px; height: 40px; margin: 0; padding: 0; border: 0; }
.area { position: absolute; width: 300px; height: 200px; overflow: auto; }
.fixed { position: fixed; height: 40px; }
.stuck { position: sticky; top: 0; height: 40px; }
.moved { transform: translateY(-500px); }
.clip { overflow: clip; }
''';

String _to(int top, {int height = 40}) =>
    '<button className="to" style={{ top: "${top}px", height: "${height}px" }}>T</button>';

String _in(String name, int top, String held) =>
    '<div className="$name" style={{ top: "${top}px" }}>$held</div>';

String _field(int top, String type) =>
    '<input className="to" type="$type" defaultValue="1" style={{ top: "${top}px" }} />';

const _go =
    '<button className="go" style={{ top: "1000px" }} onKeyDown={() => say("on")}>G</button>';

const _long = '<div style={{ height: "2000px" }} />';

void main() {
  final apps = LiveApps()..start();

  Future<(LiveApp, ScrollController)> open(
    WidgetTester tester,
    String view, {
    double at = 800,
    String from = 'go',
  }) async {
    final page = ScrollController();
    final after = FocusNode();
    addTearDown(page.dispose);
    addTearDown(after.dispose);
    final app = await apps.open(
      tester,
      '<main>$view</main>',
      css: _css,
      around: (app) => SingleChildScrollView(
        controller: page,
        child: Column(
          children: [
            app,
            const SizedBox(height: 1000),
            if (from == 'after')
              Focus(focusNode: after, child: const SizedBox(width: 50)),
          ],
        ),
      ),
    );
    final start = from == 'after'
        ? after
        : app.page.input.focusOf(app.box(from));
    start.requestFocus();
    await app.rest();
    page.jumpTo(at);
    await app.rest();
    return (app, page);
  }

  testWidgets(
    'Find reveals drawn text across styles and restores focus',
    variant: TargetPlatformVariant.only(.macOS),
    (tester) async {
      final (app, page) = await open(
        tester,
        '$_go<p>Vienna</p><p style={{display:"none"}}>Vienna</p>'
        '<p style={{visibility:"hidden"}}>Vienna</p><details><summary>Places</summary>Vienna</details>'
        '<div style={{overflow:"clip",height:0}}>Vienna</div>'
        '<div style={{overflow:"hidden",height:1,width:1}}>Vienna</div>'
        '<p style={{fontSize:0}}>Vienna</p><p style={{color:"transparent"}}>Vienna</p>'
        '<p style={{position:"absolute",left:-9000}}>Vienna</p>'
        '<p style={{opacity:0}}>Vienna</p><input type="password" defaultValue="Vienna" />'
        '${_in("area", 2000, '<div style={{height:900}}/><p style={{userSelect:"none"}}>Vie<b>nna</b></p>')}',
      );
      final focus = primaryFocus;
      await tester.sendKeyDownEvent(.metaLeft);
      await tester.sendKeyEvent(.keyF);
      await tester.sendKeyUpEvent(.metaLeft);
      await app.rest();
      final field = find.byKey(const Key('document find field'));
      expect(field, findsOneWidget);
      await tester.enterText(field, 'vienna');
      await app.rest();
      expect(find.text('1/2'), findsOneWidget);
      expect(page.offset, 0);
      await tester.tap(find.byKey(const Key('document find next')));
      await app.rest();
      expect(find.text('2/2'), findsOneWidget);
      expect(page.offset, greaterThan(1400));
      expect(app.box('area').scroll.dy, greaterThan(650));
      await tester.sendKeyEvent(.escape);
      await app.rest();
      expect(field, findsNothing);
      expect(primaryFocus, focus);
    },
  );

  testWidgets('Find follows a redraw while the query stays open', (
    tester,
  ) async {
    final app = await apps.open(
      tester,
      '<main><p className="a" style={{width:112}}>Vienna Airport</p><input className="day" type="date" /><p className="b" onPointerEnter={() => say("Vienna")}>Travel</p><p>{said}</p></main>',
      css: 'main { font: 16px Ahem; }',
    );
    final at = app.rect(app.box('a')).topLeft + const Offset(4, 8);
    app.page.input.focusOf(app.box('day')).requestFocus();
    await app.rest();
    await tester.sendKeyDownEvent(.controlLeft);
    await tester.sendKeyEvent(.keyF);
    await tester.sendKeyUpEvent(.controlLeft);
    await app.rest();
    final field = find.byKey(const Key('document find field'));
    for (final text in ['vienna airport', 'vienna']) {
      await tester.enterText(field, text);
      await app.rest();
      expect(find.text('1/1'), findsOneWidget, reason: text);
    }
    final mouse = await tester.createGesture(kind: .mouse);
    await mouse.moveTo(at);
    await mouse.moveTo(app.rect(app.box('b')).center);
    await app.rest();
    expect(find.text('1/2'), findsOneWidget);
    expect(app.box('a').all.any((b) => b.selection != null), isTrue);
    await mouse.removePointer();
  }, variant: TargetPlatformVariant.only(.linux));

  for (final (name, view, end) in [
    ('a visible element stays', _to(1360), [800]),
    ('a visible field stays', _field(1360, 'text'), [800]),
    ('a hidden field is centered', _field(2000, 'text'), [1720]),
    ('an element partly below shows whole', _to(1380), [820]),
    ('an element partly above shows whole', _to(780), [780]),
    ('a hidden element is centered', _to(2000), [1720]),
    ('a hidden slider is centered', _field(2000, 'range'), [1720]),
    ('an element that fills the view stays', _to(700, height: 900), [800]),
    ('a tall element shows its near edge', _to(1200, height: 900), [1200]),
    (
      'only what an area shows counts',
      _in('area', 300, _to(0, height: 900)),
      [100, 0],
    ),
    (
      'nested areas and the page all center a hidden element',
      _in('area', 2000, _in('area', 600, '$_long${_to(600)}')),
      [1800, 520, 600],
    ),
    (
      'nested areas and the page all show a tall element',
      _in('area', 2000, _in('area', 600, _to(0, height: 900))),
      [1800, 0, 600],
    ),
    (
      'a moved element that shows in its area stays',
      _in('area', 1100, '${_in('moved', 0, _to(600))}$_long'),
      [800, 0],
    ),
    (
      'a stuck element that shows in its area stays',
      _in('area down', 1100, '${_in('stuck', 0, _to(0))}$_long'),
      [800, 900],
    ),
    (
      'an area that only clips stays',
      _in('area clip', 1100, '$_long${_to(600)}'),
      [1420, 0],
    ),
    ('a fixed element holds the page', _in('fixed', -300, _to(0)), [800]),
    (
      'what the key itself moves is found',
      '<button className="to" style={{ top: said ? "2000px" : "1100px" }} />',
      [1720],
    ),
  ]) {
    testWidgets('Tab: $name', (tester) async {
      final (app, page) = await open(tester, '$_go$view');
      if (view.contains('area down')) {
        app.page.input.scrolls.by(app.box('area'), const Offset(0, 900));
      }
      await app.keys([LogicalKeyboardKey.tab]);
      await tester.pump(const Duration(seconds: 1));
      expect(app.page.input.focusOf(app.box('to')).hasFocus, isTrue);
      final areas = [
        for (var up = app.box('to').anchor; up != null; up = up.anchor)
          if (up.clips) up.scroll.dy.round(),
      ];
      expect([page.offset.round(), ...areas], end);
    });
  }

  testWidgets('a Tab answered after the focus moved on does nothing', (
    tester,
  ) async {
    final other = _to(1100).replaceAll('"to"', '"other"');
    final (app, page) = await open(tester, '$_go${_to(2000)}$other');
    final node = app.page.input.focusOf(app.box('other'));
    await tester.sendKeyEvent(.tab);
    node.requestFocus();
    await app.rest();
    expect((node.hasFocus, page.offset), (true, 800));
  });
}
