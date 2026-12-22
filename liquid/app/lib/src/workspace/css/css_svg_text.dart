import 'dart:math' as math;

import 'package:flutter/painting.dart';

import 'css_box.dart';
import 'css_limits.dart';
import 'css_shape.dart';
import 'css_style.dart';
import 'css_svg_shape.dart';

typedef SvgBrush = Paint? Function(String name, Rect bounds);

typedef _Run = ({Shaped shaped, double x, double y});

final class SvgText {
  SvgText(this.shaper, this.box, this.view);

  final TextShaper shaper;
  final Box box;
  final Size view;

  CssStyle get style => box.style;

  late final String words = () {
    final all = [
      for (final child in box.children)
        if (child.tag == '#text') '${child.props['text']}',
    ].join();
    return style.preserves(0x20)
        ? all.replaceAll(RegExp(r'[\n\t]'), ' ')
        : all.replaceAll(RegExp(r'\s+'), ' ').trim();
  }();

  late final Shaped _font = shaper.strut(style);

  double _shift(double scale) {
    double whole(double length) => (length * scale).roundToDouble() / scale;
    final up = whole(_font.exactAscent);
    final down = whole(_font.exactDescent);
    return switch (style.str('dominant-baseline')) {
      'middle' => style.n('x-height') / 2,
      'central' => (up - down) / 2,
      'hanging' => up * 0.8,
      'mathematical' => up / 2,
      'text-before-edge' || 'text-top' => up,
      'text-after-edge' || 'text-bottom' || 'ideographic' => -down,
      _ => 0.0,
    };
  }

  List<double> _places(String name, double basis) => [
    for (final part
        in '${box.props[name] ?? ''}'
            .trim()
            .split(RegExp(r'[\s,]+'))
            .take(maxSvgPlaces))
      if (part.isNotEmpty) lengthOf(part, basis, style.fontSize),
  ];

  late final List<_Run> _runs = () {
    final made = <_Run>[];
    final (xs, ys) = (_places('x', view.width), _places('y', view.height));
    final (dx, dy) = (_places('dx', view.width), _places('dy', view.height));
    final chars = words.runes.length;
    final placed = [xs, ys, dx, dy].map((list) => list.length).reduce(math.max);
    final cuts = placed <= 1 ? 1 : math.min(placed, chars);
    double? at(List<double> list, int index) =>
        index < list.length ? list[index] : null;
    var (x, y, from, index) = (0.0, 0.0, 0, 0);
    var chunk = 0;
    void anchor() {
      if (chunk >= made.length) return;
      final wide = x - made[chunk].x;
      final back = switch (style.str('text-anchor')) {
        'middle' => wide / 2,
        'end' => wide,
        _ => 0.0,
      };
      for (var i = chunk; i < made.length; i++) {
        final (:shaped, x: at, y: down) = made[i];
        made[i] = (shaped: shaped, x: at - back, y: down);
      }
      chunk = made.length;
    }

    while (from < words.length) {
      final char = words.codeUnitAt(from);
      final wide = char >= 0xd800 && char < 0xdc00 ? 2 : 1;
      final to = index < cuts - 1 ? from + wide : words.length;
      final (newX, newY) = (at(xs, index), at(ys, index));
      if (newX != null || newY != null) anchor();
      x = (newX ?? x) + (at(dx, index) ?? 0);
      y = (newY ?? y) + (at(dy, index) ?? 0);
      final shaped = shaper.shape(words.substring(from, to), style);
      made.add((shaped: shaped, x: x, y: y));
      x += shaped.width;
      (from, index) = (to, index + 1);
    }
    anchor();
    return made;
  }();

  late final Rect bounds =
      _runs.fold<Rect?>(null, (all, run) {
        final (:shaped, :x, :y) = run;
        final base = y + _shift(1);
        final rect = Rect.fromLTRB(
          x,
          base - shaped.exactAscent,
          x + shaped.width,
          base + shaped.exactDescent,
        );
        return all?.expandToInclude(rect) ?? rect;
      }) ??
      Rect.zero;

  void paint(Canvas canvas, SvgBrush brush) {
    if (words.isEmpty) return;
    final matrix = canvas.getTransform();
    final (across, down, top) = (matrix[1], matrix[5], matrix[13]);
    final flat = across.abs() < 1e-6 && matrix[4].abs() < 1e-6 && down != 0;
    final grown = math.sqrt((matrix[0] * down - across * matrix[4]).abs());
    final shift = _shift(grown > 0 ? grown : 1);
    for (final name in paintOrder(style)) {
      final paint = brush(name, bounds);
      if (paint == null) continue;
      for (final (:shaped, :x, :y) in _runs) {
        final base = y + shift;
        final level = flat
            ? ((top + down * base).roundToDouble() - top) / down
            : base;
        shaper
            .shape(shaped.text, style, brush: paint)
            .paint(canvas, Offset(x, level));
      }
    }
  }
}
