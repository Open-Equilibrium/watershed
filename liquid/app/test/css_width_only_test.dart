import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/css/css_beside.dart';
import 'package:liquid/src/workspace/css/css_box.dart';
import 'package:liquid/src/workspace/css/css_flow.dart';
import 'package:liquid/src/workspace/css/css_fonts.dart';
import 'package:liquid/src/workspace/css/css_ink.dart';
import 'package:liquid/src/workspace/css/css_layout.dart';
import 'package:liquid/src/workspace/css/css_layout_native.dart';
import 'package:liquid/src/workspace/css/css_lines.dart';
import 'package:liquid/src/workspace/css/css_replaced.dart';
import 'package:liquid/src/workspace/css/css_scene.dart';

import 'css_kit.dart';

final class _Flat() implements InlineHost {
  @override
  Atomic atomic(Box box) => throw StateError('no box stands in this text');

  @override
  Sides sides(Box box) => (margin: .zero, border: .zero, padding: .zero);
}

final class _Asking(final LayoutHost inner, {required final bool whole})
    implements LayoutHost {
  final open = <Box>[];
  int asked = 0;

  @override
  double get view => inner.view;

  @override
  Measured measure(
    Box box,
    double knownWidth,
    double knownHeight,
    double width,
    double height,
    double basis,
    List<Band>? around, {
    bool widthOnly = false,
  }) {
    asked++;
    final made = inner.measure(
      box,
      knownWidth,
      knownHeight,
      width,
      height,
      basis,
      around,
      widthOnly: widthOnly && !whole,
    );
    if (made.height < 0) open.add(box);
    return made;
  }

  @override
  Natural? natural(Box box) => inner.natural(box);

  @override
  void settle(Box box) => inner.settle(box);

  @override
  void stage(Box box) => inner.stage(box);
}

const _words = 'first second third fourth';

Scene _scene(Map<String, Object?> tree, List<Map<String, Object?>> styles) {
  final scene = Scene(AppInk(fonts: CssFonts(), images: (_) => null));
  addTearDown(scene.dispose);
  return scene..update({
    ...tree,
    'css': {'styles': styles},
  });
}

Scene _paragraph([
  Map<String, Object?> style = const {},
  Map<String, Object?>? inner,
]) => _scene(
  el('p', 0, 0, [
    _words,
    if (inner != null) el('i', 1, 1, ['in']),
  ]),
  [
    {'display': 'block', 'font-size': 10, ...style},
    ?inner,
  ],
);

Box _text(Scene scene) =>
    scene.root!.all.firstWhere((box) => box.isText && box.parent!.tag == 'p');

Measured _least(
  Scene scene, {
  bool widthOnly = true,
  double knownWidth = -1,
  double width = minContent,
  List<Band>? around,
}) => scene.measure.measure(
  _text(scene),
  knownWidth,
  -1,
  width,
  minContent,
  -1,
  around,
  widthOnly: widthOnly,
);

List<Object?> _seen(InlineLines lines) => [
  lines.rows,
  lines.height,
  lines.first,
  lines.last,
  for (final part in lines.placed) (part.runtimeType, part.piece, part.place),
];

List<Object?> _placed(Box root) => [
  for (final box in root.all) ...[
    (box.tag, box.pos, box.size, box.content, box.border, box.padding),
    if (box.lines case final lines?) ..._seen(lines),
  ],
];

void main() {
  for (final (name, inner) in [
    ('plain', null),
    ('inline', <String, Object?>{'display': 'inline', 'font-weight': 700}),
  ]) {
    test('the least width of $name text places its lines only when read', () {
      final whole = _paragraph(const {}, inner);
      final full = _least(whole, widthOnly: false);
      final scene = _paragraph(const {}, inner);
      final (text, hosts) = (_text(scene), <double>[]);
      final flow = text.flow = TextFlow(text, scene.measure.shaper, (width) {
        hosts.add(width);
        return _Flat();
      }, -1);
      final made = _least(scene);
      expect(made.width, full.width);
      expect(made.height, isNegative);
      expect(hosts.where((width) => width >= 0), isEmpty);
      expect(_seen(flow.latest!), _seen(_text(whole).flow!.latest!));
      expect(flow.latest, same(flow.latest));
      expect(hosts.where((width) => width >= 0), [made.width]);
      flow.at(200);
      _least(scene);
      expect(flow.at(300), same(flow.latest));
    });
  }

  test('every other request is answered whole', () {
    final (beside, upright) = (_paragraph(), _paragraph());
    _least(beside, around: const [(y: 0, left: 0, right: 50)]);
    _text(upright).layout = BoxLayout(
      upright.root!,
      upright.measure,
      standing: true,
    );
    for (final made in [
      _least(_paragraph(), widthOnly: false),
      _least(_paragraph(), knownWidth: 80),
      _least(_paragraph(), width: 80),
      _least(_paragraph(), width: maxContent),
      _least(_paragraph(), around: const []),
      _least(beside),
      _least(upright),
      for (final inner in const [
        {'display': 'inline-block', 'width': 30},
        {'display': 'block', 'float': 'left', 'width': 30},
        {'display': 'block', 'position': 'absolute'},
      ])
        _least(_paragraph(const {}, inner)),
    ]) {
      expect(made.height, greaterThan(0));
    }
  });

  test('the least width is that of the widest word on its line', () {
    for (final (words, style, width)
        in <(String, Map<String, Object?>, double)>[
          ('aa bbb c', const {}, 30),
          ('aa bbb c', const {'letter-spacing': -2}, 24),
          ('aa bbb c', const {'word-spacing': -15}, 30),
          ('aa bbb c', const {'text-indent': 25}, 45),
          ('aa bbb  c', const {'white-space': 'pre-wrap'}, 30),
          ('a\tbbb', const {'white-space': 'pre-wrap'}, 80),
          ('a\nbbbb c', const {'white-space': 'pre-line'}, 40),
          ('aaa\u00adbb', const {}, 40),
          ('aaa bbb', const {'overflow-wrap': 'anywhere'}, 10),
        ]) {
      final scene = _scene(el('p', 0, 0, [words]), [
        {'display': 'block', 'font-size': 10, ...style},
      ]);
      expect(_least(scene).width, width, reason: '$words $style');
    }
  });

  test('a ruby below text hears of lines placed late', () {
    double tall({required bool least, bool widthOnly = false}) {
      final scene = _scene(
        el('div', 0, 0, [
          el('p', 1, 1, [
            'a ',
            el('b', 2, 2, ['big']),
            ' c',
          ]),
          el('p', 3, 3, [
            el('ruby', 4, 4, [
              'word',
              el('rt', 5, 5, ['up']),
            ]),
          ]),
        ]),
        [
          {'display': 'block', 'font-size': 10},
          {'display': 'block', 'font-size': 10, 'line-height': 4},
          {
            'display': 'inline',
            'font-size': 30,
            'line-height': {'px': 40},
          },
          {'display': 'block', 'font-size': 10, 'line-height': 1},
          {'display': 'ruby', 'font-size': 10, 'line-height': 1},
          {'display': 'ruby-text', 'font-size': 10, 'line-height': 1},
        ],
      );
      final [above, below] = [
        for (final block in scene.root!.children) block.children.single,
      ];
      Measured ask(Box box, double known, {bool widthOnly = false}) =>
          scene.measure.measure(
            box,
            known,
            -1,
            known >= 0 ? known : minContent,
            maxContent,
            -1,
            null,
            widthOnly: widthOnly,
          );
      ask(above, 300);
      if (least) {
        final made = ask(above, -1, widthOnly: widthOnly);
        expect(made.height < 0, widthOnly);
      }
      return ask(below, 300).height;
    }

    final whole = tall(least: true);
    expect(tall(least: false), greaterThan(whole));
    expect(tall(least: true, widthOnly: true), whole);
  });

  for (final (name, columns, style) in [
    ('plain', null, const <String, Object?>{}),
    (
      'clamped',
      'min-content',
      const {'line-clamp': 2, 'overflow-x': 'hidden', 'overflow-y': 'hidden'},
    ),
    ('justified', null, const {'text-indent': 12, 'text-align': 'justify'}),
    ('balanced', null, const {'text-wrap-style': 'balance'}),
    ('unbroken', null, const {'white-space': 'nowrap'}),
  ]) {
    test('$name text lies the same without the lines nobody reads', () {
      (List<Object?>, _Asking) laid({required bool whole}) {
        final scene = _scene(
          el('div', 0, 0, [
            for (var at = 1; at < 9; at += 2)
              el('p', at, 1, [
                el('b', at + 1, 2, ['$at']),
                ' $_words',
              ]),
          ]),
          [
            {
              'display': 'grid',
              'font-size': 10,
              'column-gap': 10,
              'grid-template-columns': List.filled(2, columns ?? {'fr': 1}),
            },
            {'display': 'block', ...style},
            {'display': 'inline', 'font-weight': 700},
          ],
        );
        final host = _Asking(scene.measure, whole: whole);
        final layout = BoxLayout(scene.root!, host);
        final seen = <Object?>[];
        for (final width in [300.0, 300.0, 90.0, 400.0]) {
          layout
            ..dirty(_text(scene))
            ..compute(width, maxContent);
          seen.addAll(_placed(scene.root!));
        }
        return (seen, host);
      }

      final (usual, all) = laid(whole: true);
      final (seen, some) = laid(whole: false);
      expect(all.open, isEmpty);
      expect(some.open.toSet(), hasLength(4));
      expect(some.asked, all.asked);
      expect(seen, usual);
    });
  }
}
