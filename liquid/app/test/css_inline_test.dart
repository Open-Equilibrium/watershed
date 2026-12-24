import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/css/css_marker.dart';

import 'css_conformance/live.dart';

void main() {
  final apps = LiveApps()..start();

  testWidgets('a list counts in the digits of its script', (tester) async {
    final app = await apps.open(
      tester,
      '<ol start={18}><li className="a">x</li><li className="b">x</li></ol>',
      css: '.a { list-style-type: persian; } .b { list-style-type: thai; }',
    );
    expect(
      [
        for (final name in ['a', 'b']) markerText(app.box(name)),
      ],
      ['۱۸. ', '๑๙. '],
    );
  });

  testWidgets('a press reaches the words an inline layer shows there', (
    tester,
  ) async {
    final app = await apps.open(
      tester,
      '''
<p id="p" className="p">Words <a id="link" className="link">go on over the lines<i id="tip" className="tip"></i></a> and
<b id="low" className="low">sunk<i id="box" className="box"></i></b></p>
''',
      css:
          'p { width: 200px; height: 300px; margin: 0; position: relative; }'
          ' .link { position: relative; opacity: .5; }'
          ' .tip { position: absolute; left: 0; top: 40px; width: 20px; height: 200px; }'
          ' .low { position: relative; top: 100px; }'
          ' .box { display: inline-block; width: 10px; height: 10px; }',
    );
    final (link, low) = (app.box('link'), app.box('low'));
    final (first, sunk) = (app.rect(link), app.rect(low));
    String at(Offset at) {
      final scene = app.page.input.scene;
      final box = scene.hit(at * scene.scale)!;
      return '${box.props['id']}';
    }

    expect(at(first.topRight + const Offset(-60, 15)), 'link');
    expect(at(first.topLeft + const Offset(5, 5)), 'p');
    expect(
      at(app.rect(app.box('tip')).bottomLeft + const Offset(5, -5)),
      'tip',
    );
    expect(at(sunk.topLeft + const Offset(5, 10)), 'low');
    expect(at(sunk.topLeft + const Offset(5, -90)), isNot('low'));
    expect(at(app.rect(app.box('box')).center), 'box');
  });

  testWidgets('words written in parts are set as one', (tester) async {
    final app = await apps.open(
      tester,
      '<p className="p">{12}:{30} <b>a</b>{"b"}</p>',
    );
    final pieces = app.box('p').children.single.pieces!;
    expect(
      [for (final piece in pieces) piece.text].where((text) => text != ''),
      ['12:30 ', 'a', 'b'],
    );
  });

  testWidgets('a space at the end of a block is not set with its word', (
    tester,
  ) async {
    final app = await apps.open(
      tester,
      '<div><p>{"To: "}</p><p>To: <b> </b></p><p>To: <i className="i"/></p>'
      '<p className="pre">{"To: "}</p></div>',
      css: '.i { display: inline-block; } .pre { white-space: pre-wrap; }',
    );
    final words = [
      for (final box in app.page.input.scene.root!.all)
        if (box.pieces case final pieces?) pieces.map((it) => it.text).join(),
    ];
    expect(words, ['To:', 'To:', 'To: \ufffc', 'To: ']);
  });

  testWidgets('each part of a word is as wide as its own whole units', (
    tester,
  ) async {
    final app = await apps.open(
      tester,
      '<div><b className="parts">{"x"}{"x"}</b><b className="whole">xx</b></div>',
      css: 'b { display: inline-block; font: 10.02px Ahem; }',
    );
    double units(String name) => app.box(name).size.width * 64;
    expect(units('whole'), (2 * 10.02 * 64).ceil());
    expect(units('parts'), 2 * (10.02 * 64).ceil());
  });
}
