import 'dart:ui' show Size;

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/css/css_fonts.dart';
import 'package:liquid/src/workspace/css/css_ink.dart';
import 'package:liquid/src/workspace/css/css_layout_native.dart'
    show maxContent;
import 'package:liquid/src/workspace/css/css_lines.dart';
import 'package:liquid/src/workspace/css/css_marker.dart';
import 'package:liquid/src/workspace/css/css_measure.dart';
import 'package:liquid/src/workspace/css/css_scene.dart';
import 'package:liquid/src/workspace/css/css_value.dart' show Json;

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

  test('a resolved row height reuses the lines at the same width', () {
    final scene = paragraph();
    final first = measure(scene, 300, -1);
    expect(first.rows, hasLength(1));
    expect(measure(scene, 300, first.height), same(first));
    final narrow = measure(scene, 65, 80);
    expect(narrow.rows.length, greaterThan(1));
    scene.forget();
    final fresh = measure(scene, 65, 80);
    expect(fresh, isNot(same(narrow)));
    expect(fresh.rows, narrow.rows);
    expect(fresh.first, narrow.first);
  });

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

  test('settled text is not laid again for a new height', () {
    final scene = paragraph()..layout(300);
    final text = scene.root!.children.single;
    final settled = text.lines!;
    final before = settled.parts.first.rect;
    final next = measure(scene, text.size.width, text.flow!.basis + 100);
    expect(next, same(settled));
    expect(next.parts.first.rect, before);
  });

  for (final (name, style, inner) in <(String, Json, Json)>[
    ('words', const {}, const {}),
    (
      'words led by a share of the height',
      const {},
      const {
        'position': 'relative',
        'top': [0, 10],
      },
    ),
    (
      'a box as high as a share',
      const {},
      const {
        'display': 'inline-block',
        'width': 10,
        'height': [0, 50],
      },
    ),
    (
      'a float as high as a share',
      const {},
      const {
        'display': 'block',
        'float': 'left',
        'width': 10,
        'height': [0, 50],
      },
    ),
    (
      'upright words',
      const {'writing-mode': 'vertical-rl'},
      const {'writing-mode': 'vertical-rl', 'position': 'relative'},
    ),
  ]) {
    test('$name lie the same however high they were before', () {
      Scene tall() =>
          Scene(AppInk(fonts: CssFonts(), images: (_) => null))..update({
            ...el('p', 0, 0, [
              'first second ',
              el('i', 1, 1, ['third']),
              ' fourth',
            ]),
            'css': {
              'styles': [
                {'display': 'block', 'font-size': 10, ...style},
                {'display': 'inline', 'font-size': 10, ...inner},
              ],
            },
          });
      List<Object?> seen(Scene scene, List<double> heights) {
        addTearDown(scene.dispose);
        scene.layout(90);
        final text = scene.root!.all.firstWhere((box) => box.isText);
        late InlineLines lines;
        for (final height in heights) {
          scene.measure.measure(text, 60, -1, 60, maxContent, height, null);
          text.size = text.layout!.standing
              ? Size(text.size.width, 60)
              : Size(60, text.size.height);
          scene.measure.settle(text);
          lines = text.lines!;
        }
        return [
          lines.rows,
          lines.height,
          lines.reach(60, back: true),
          for (final part in lines.placed) (part.runtimeType, part.place),
          for (final box in text.inlines) (box.pos, box.size),
        ];
      }

      expect(seen(tall(), [100, 200, 40, 200]), seen(tall(), [200]));
    });
  }

  for (final kind in ['inline-block', 'float']) {
    test('a percentage-height $kind resizes at the same width', () {
      final scene = paragraph(kind);
      double height(double basis) => measure(
        scene,
        300,
        basis,
      ).parts.whereType<AtomicPart>().single.rect.height;
      expect(height(100), 50);
      expect(height(200), 100);
    });
  }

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
