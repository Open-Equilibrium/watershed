import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/widgets.dart' show StringCharacters;

import 'css_shape.dart';

const _upright = [
  (0xa7, 0xa7),
  (0xa9, 0xa9),
  (0xae, 0xae),
  (0xb1, 0xb1),
  (0xbc, 0xbe),
  (0xd7, 0xd7),
  (0xf7, 0xf7),
  (0x1100, 0x11ff),
  (0x2016, 0x2016),
  (0x2020, 0x2021),
  (0x2030, 0x2031),
  (0x203b, 0x203c),
  (0x2042, 0x2042),
  (0x2047, 0x2049),
  (0x2051, 0x2051),
  (0x2100, 0x2101),
  (0x2103, 0x2109),
  (0x210f, 0x210f),
  (0x2113, 0x2114),
  (0x2116, 0x2117),
  (0x211e, 0x2123),
  (0x2139, 0x213b),
  (0x2150, 0x218f),
  (0x221e, 0x221e),
  (0x2234, 0x2235),
  (0x2300, 0x2307),
  (0x231a, 0x231b),
  (0x23e9, 0x2422),
  (0x2424, 0x24ff),
  (0x25a0, 0x2619),
  (0x2620, 0x2767),
  (0x2776, 0x2793),
  (0x2b12, 0x2b2f),
  (0x2b50, 0x2b59),
  (0x2e80, 0xa4cf),
  (0xa960, 0xa97f),
  (0xac00, 0xd7ff),
  (0xe000, 0xfaff),
  (0xfe10, 0xfe1f),
  (0xfe30, 0xfe6f),
  (0xff01, 0xff60),
  (0xffe0, 0xffe7),
  (0x1f000, 0x1faff),
  (0x20000, 0x3fffd),
];

bool standsUp(int code) =>
    _upright.any((range) => range.$1 <= code && code <= range.$2);

typedef StandingRun = ({
  int from,
  int to,
  double at,
  double wide,
  double rise,
  bool upright,
  Shaped shaped,
});

List<(int, int, bool)> standingRuns(String text, {required bool upright}) {
  final runs = <(int, int, bool)>[];
  var at = 0;
  for (final cluster in text.characters) {
    final (from, to) = (at, at + cluster.length);
    at = to;
    final stands = upright || standsUp(cluster.runes.first);
    if (runs.lastOrNull case (final start, _, false) when !stands) {
      runs.last = (start, to, false);
    } else {
      runs.add((from, to, stands));
    }
  }
  return runs;
}

final class Standing(
  final Shaped whole,
  final List<StandingRun> runs, {
  final bool combined = false,
}) implements Shaped {
  @override
  String get text => whole.text;

  @override
  ui.Paragraph get paragraph => whole.paragraph;

  @override
  double get lead => 0;

  @override
  double get size => whole.size;

  @override
  Iterable<(ui.Paragraph, ui.Paint?)> get more => const [];

  @override
  double get letterAscent => whole.ascent;

  @override
  double get exactAscent => whole.exactAscent;

  @override
  double get exactDescent => whole.exactDescent;

  @override
  late final double descent = ((whole.ascent + whole.descent) / 2)
      .floorToDouble();

  @override
  late final double ascent = whole.ascent + whole.descent - descent;

  @override
  double under(double size) =>
      whole.ascent -
      ascent +
      (size > 0 ? size * exactDescent / (exactAscent + exactDescent) : 0);

  @override
  double get gap => whole.gap;

  @override
  double get baseline => whole.baseline;

  @override
  late final double above =
      ascent +
      ((whole.above + whole.below - ascent - descent) / 2).floorToDouble();

  @override
  late final double below = whole.above + whole.below - above;

  @override
  bool get mixed => whole.mixed;

  @override
  double get tall => whole.tall;

  @override
  void paint(ui.Canvas canvas, ui.Offset start, [ui.Offset thrown = .zero]) {
    final flat = start.dy - ascent + whole.ascent;
    final middle = start.dy + (descent - ascent) / 2;
    for (final run in runs) {
      final x = start.dx + run.at;
      if (!run.upright) {
        run.shaped.paint(canvas, ui.Offset(x, flat), thrown);
        continue;
      }
      canvas
        ..save()
        ..translate(x, middle)
        ..rotate(-math.pi / 2);
      if (combined && run.shaped.width > run.wide) {
        canvas.scale(run.wide / run.shaped.width, 1);
      }
      final from = ui.Offset(-run.shaped.width / 2, run.rise);
      run.shaped.paint(canvas, from, thrown);
      canvas.restore();
    }
  }

  @override
  double get width => between(0, text.length);

  @override
  double between(int from, int to) {
    if (combined) return runs.single.wide * (to - from) / text.length;
    var (wide, first, last) = (0.0, 0, runs.length);
    while (first < last) {
      final middle = (first + last) >> 1;
      if (runs[middle].to <= from) {
        first = middle + 1;
      } else {
        last = middle;
      }
    }
    for (var at = first; at < runs.length && runs[at].from < to; at++) {
      final run = runs[at];
      wide += run.upright || from <= run.from && to >= run.to
          ? run.wide
          : run.shaped.between(
              math.max(from, run.from) - run.from,
              math.min(to, run.to) - run.from,
            );
    }
    return wide;
  }

  @override
  Iterable<Glyph> glyphs(String words) sync* {
    for (final run in runs) {
      final own = words.substring(run.from, run.to);
      if (run.upright) {
        yield (
          left: run.at,
          right: run.at + run.wide,
          upright: true,
          sign: own,
        );
        continue;
      }
      for (final (:left, :right, upright: _, :sign) in run.shaped.glyphs(own)) {
        yield (
          left: run.at + left,
          right: run.at + right,
          upright: false,
          sign: sign,
        );
      }
    }
  }
}
