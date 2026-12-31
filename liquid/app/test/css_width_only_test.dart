import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/css/css_beside.dart';
import 'package:liquid/src/workspace/css/css_box.dart';
import 'package:liquid/src/workspace/css/css_flow.dart';
import 'package:liquid/src/workspace/css/css_fonts.dart';
import 'package:liquid/src/workspace/css/css_ink.dart';
import 'package:liquid/src/workspace/css/css_layout.dart';
import 'package:liquid/src/workspace/css/css_layout_native.dart';
import 'package:liquid/src/workspace/css/css_lines.dart';
import 'package:liquid/src/workspace/css/css_scene.dart';

import 'css_kit.dart';

final class _Flat() implements InlineHost {
  @override
  Atomic atomic(Box box) => throw StateError('no box stands in this text');

  @override
  Sides sides(Box box) => (margin: .zero, border: .zero, padding: .zero);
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

void main() {
  test('a fitting run takes the same piece reads as one word', () {
    final scene = _paragraph();
    final block = _text(scene).parent!;
    int reads(String words) {
      final pieces = Counted([Piece(.text, block, text: words)]);
      final box = Box('#text', const {}, block.style, pieces: pieces)
        ..parent = block;
      final flow = TextFlow(box, scene.measure.shaper, (_) => _Flat(), -1);
      expect(flow.at(600).parts, hasLength(1));
      final count = pieces.reads;
      if (words.contains(' ')) expect(flow.at(60).rows.length, greaterThan(1));
      return count;
    }

    expect(reads(_words), reads('first'));
  });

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
}
