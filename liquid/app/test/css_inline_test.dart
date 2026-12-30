import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/css/css_fonts.dart';
import 'package:liquid/src/workspace/css/css_ink.dart';
import 'package:liquid/src/workspace/css/css_layout_native.dart'
    show maxContent;
import 'package:liquid/src/workspace/css/css_lines.dart';
import 'package:liquid/src/workspace/css/css_measure.dart';
import 'package:liquid/src/workspace/css/css_scene.dart';

import 'css_conformance/live.dart';
import 'css_kit.dart';

void main() {
  final apps = LiveApps()..start();

  Scene paragraph([String? embedded]) {
    final scene = Scene(AppInk(fonts: CssFonts(), images: (_) => null));
    addTearDown(scene.dispose);
    return scene..update({
      ...el('p', 0, 0, [
        'first second third',
        if (embedded != null) el('i', 0, 1),
      ]),
      'css': {
        'styles': [
          {'display': 'block', 'font-size': 10},
          {
            'display': 'inline-block',
            if (embedded == 'float') 'float': 'left',
            'width': 10,
            'height': [0, 50],
          },
        ],
      },
    });
  }

  InlineLines measure(
    Scene scene,
    double width,
    double basis, {
    BoxMeasure? using,
  }) {
    final text = scene.root!.children.single;
    (using ?? scene.measure).measure(
      text,
      width,
      -1,
      width,
      maxContent,
      basis,
      null,
    );
    return text.flow!.latest!;
  }

  void expectIndependent(InlineLines original, InlineLines next) {
    final before = original.parts.first.rect;
    expect(next.rows, original.rows);
    expect(next.parts.first.rect, before);
    next.parts.first.lower(1);
    expect(next.parts.first.rect.top, before.top + 1);
    expect(original.parts.first.rect, before);
  }

  for (final basis in [100.0, 200.0]) {
    test('a different shaper places its own lines at height basis $basis', () {
      final scene = paragraph();
      final first = measure(scene, 300, 100);
      final next = measure(scene, 300, basis, using: BoxMeasure(scene.ink));
      expectIndependent(first, next);
    });
  }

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
}
