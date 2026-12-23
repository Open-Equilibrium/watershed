import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/css/css_box.dart';
import 'package:liquid/src/workspace/css/css_svg_hit.dart';
import 'package:liquid/src/workspace/css/css_words.dart';

import 'css_conformance/live.dart';

void main() {
  final apps = LiveApps()..start();

  testWidgets('a press reaches what is drawn there and nothing cut away', (
    tester,
  ) async {
    final app = await apps.open(tester, '''
<svg className="s" width="200" height="100">
  <clipPath id="half"><rect width="50" height="100" /></clipPath>
  <symbol id="mark" viewBox="0 0 10 10"><rect id="inner" width="10" height="10" /></symbol>
  <mask id="veil"><rect width="200" height="100" fill="#fff" /></mask>
  <rect id="cut" width="100" height="40" clipPath="url(#half)" />
  <use id="copy" href="#mark" x="100" width="20" height="20" />
  <svg id="port" x="150" width="20" height="20"><rect id="wide" width="100" height="100" /></svg>
  <text id="line" x="10" y="80" fontSize="20">xx<tspan id="part">xx</tspan></text>
</svg>
''');
    await app.rest();
    final svg = app.box('s');
    List<String> at(double x, double y) {
      final found = hitSvg(svg, Offset(x, y), svg.contentRect);
      return [
        for (Box? box = found; box != null && box.shape; box = box.parent)
          if (box.props['id'] case final Object id) '$id',
      ];
    }

    expect(at(20, 20), ['cut']);
    expect(at(70, 20), isEmpty);
    expect(at(110, 10), ['copy']);
    expect(at(130, 10), isEmpty);
    expect(at(160, 10), ['wide', 'port']);
    expect(at(180, 10), isEmpty);
    expect(at(20, 75), ['line']);
    expect(at(60, 75), ['part', 'line']);
  });

  testWidgets('the title of a drawing is its name unless it has a label', (
    tester,
  ) async {
    final app = await apps.open(tester, '''
<main>
  <svg className="a"><title>Sales of May</title><rect width="5" height="5" /></svg>
  <svg className="b" aria-label="Sales"><title>Sales of May</title></svg>
  <svg className="c"><g><title>One bar</title></g></svg>
</main>
''');
    expect(['a', 'b', 'c'].map((name) => labelOf(app.box(name))), [
      'Sales of May',
      'Sales',
      '',
    ]);
  });
}
