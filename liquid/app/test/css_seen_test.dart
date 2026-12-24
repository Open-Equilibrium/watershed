import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/css/css_scene.dart';
import 'package:liquid/src/workspace/css/css_view.dart';

import 'css_conformance/live.dart';

const _table = '''
.t { height: 200px; overflow: auto; }
.r { display: flex; height: 20px; }
.r i { position: sticky; left: 0; width: 60px; background: #cde; }
.r input { width: 60px; height: 16px; }
''';

const _far = '''
main { position: relative; height: 3000px; font: 14px sans-serif; }
main > * { position: absolute; width: 60px; height: 40px; background: #48c; }
.shadow { top: 2520px; left: 0; box-shadow: 0 -260px 20px 10px #c22; }
.drop { top: 2520px; left: 80px; filter: drop-shadow(0 -260px 4px #2a2); }
.moved { top: 0; left: 160px; transform: translateY(2300px) rotate(30deg); }
.scaled { top: 2900px; left: 240px; transform: scale(3, 60); }
.blur { top: 2512px; left: 320px; filter: blur(20px); }
.ring { top: 2600px; left: 400px; outline: 140px solid #a5a; }
.words { top: 2510px; left: 480px; text-shadow: 0 -200px #000; }
.deep { top: 2700px; left: 540px; perspective: 400px; }
.deep b { display: block; height: 900px; transform: rotateX(40deg); background: #e80; }
.faded { top: 2100px; left: 0; opacity: .5; }
.faded p { position: relative; top: 150px; height: 40px; background: #000; }
.masked { top: 2250px; left: 80px; height: 900px; mask-image: linear-gradient(#000, #0000); }
.dyed { top: 2000px; left: 160px; height: 900px; mix-blend-mode: multiply; }
.fixed { position: fixed; top: 90px; left: 240px; }
.stuck { position: sticky; top: 30px; left: 320px; }
.columns { top: 2100px; left: 380px; width: 200px; height: 400px; columns: 2; }
.flies { top: 0; left: 500px; animation: fly 10s linear; }
@keyframes fly { to { transform: translateY(2600px); } }
.lead { top: 2300px; left: 480px; line-height: 0; font-size: 60px; }
''';

const _names = [
  'shadow',
  'drop',
  'moved',
  'scaled',
  'blur',
  'ring',
  'masked',
  'dyed',
  'fixed',
  'stuck',
  'flies',
];

String _rows(int count) => [
  '<div className="t">',
  for (var at = 0; at < count; at++)
    '<div className="r r$at"><i>$at</i><b>Row $at</b><input name="n$at"/></div>',
  '</div>',
].join();

void main() {
  final apps = LiveApps()..start();
  Scene scene(WidgetTester tester) =>
      tester.state<CssViewState>(find.byType(CssView)).scene;

  Future<Uint8List> drawn(WidgetTester tester, {required bool full}) async {
    scene(tester)
      ..full = full
      ..painted();
    await tester.pump();
    final page = tester.renderObject<RenderRepaintBoundary>(
      find
          .ancestor(
            of: find.byType(CssView),
            matching: find.byType(RepaintBoundary),
          )
          .first,
    );
    return (await tester.runAsync(() async {
      final image = await page.toImage();
      final bytes = (await image.toByteData())!.buffer.asUint8List();
      image.dispose();
      return bytes;
    }))!;
  }

  int records(WidgetTester tester) =>
      scene(tester).root!.all.where((box) => box.record != null).length;

  testWidgets('a long table draws only the rows in view', (tester) async {
    final app = await apps.open(tester, _rows(120), css: _table);
    final table = app.box('t');
    final scrolls = app.page.input.scrolls;
    for (final to in [0.0, 1010.0, 9999.0]) {
      scrolls.to(table, null, to, smooth: false);
      await app.rest();
      expect(records(tester), inInclusiveRange(10, 20), reason: '$to');
      final some = await drawn(tester, full: false);
      final all = await drawn(tester, full: true);
      expect(records(tester), greaterThan(120));
      expect(some, all, reason: '$to');
      scene(tester).full = false;
      scrolls.to(table, null, to - 1, smooth: false);
      await app.rest();
    }
  });

  testWidgets('a row out of view still speaks and takes the focus', (
    tester,
  ) async {
    final speech = tester.ensureSemantics();
    final app = await apps.open(tester, _rows(60), css: _table);
    expect(find.bySemanticsLabel(RegExp('Row 59')), findsOneWidget);
    final input = app.page.input;
    final fields = scene(tester).widgetBoxes;
    await app.tap(fields[8]);
    for (var at = 8; at < 30; at++) {
      await tester.sendKeyEvent(LogicalKeyboardKey.tab);
      await app.rest();
    }
    final last = scene(tester).widgetBoxes[30];
    expect(input.focusOf(last).hasFocus, isTrue);
    final frame = app.rect(app.box('t'));
    expect(frame.contains(app.rect(last).center), isTrue);
    await tester.enterText(find.byType(EditableText).at(30), 'here');
    await app.rest();
    final some = await drawn(tester, full: false);
    expect(some, await drawn(tester, full: true));
    speech.dispose();
  });

  testWidgets('what reaches into view from outside is drawn', (tester) async {
    await apps.open(
      tester,
      [
        '<main>',
        for (final name in _names) '<div className="$name">$name</div>',
        '<div className="deep"><b>deep</b></div>',
        '<div className="faded"><p>faded</p></div>',
        '<div className="words">words</div>',
        '<div className="columns">${'many words in columns ' * 40}</div>',
        '<div className="lead">Ägypten</div>',
        '</main>',
      ].join(),
      css: _far,
    );
    final stage = scene(tester);
    final wide = stage.root!.size.width.toInt();
    for (final (at, top) in [
      0.0,
      1700.0,
      2300.0,
      2480.0,
      2780.0,
      1800.0,
    ].indexed) {
      stage.step(at * 1.7);
      stage
        ..look(top - 5000, top - 4999, 0)
        ..look(top, top + 200, 0);
      final some = await drawn(tester, full: false);
      final all = await drawn(tester, full: true);
      final (from, to) = (
        top.toInt() * wide * 4,
        (top.toInt() + 200) * wide * 4,
      );
      Uint8List seen(Uint8List bytes) => .sublistView(bytes, from, to);
      expect(some.length, all.length);
      expect(seen(some), seen(all), reason: '$top');
      if (top == 0) expect(some, isNot(all));
    }
  });
}
