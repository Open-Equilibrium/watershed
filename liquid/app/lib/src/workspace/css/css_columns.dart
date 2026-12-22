import 'dart:math' as math;

import 'package:flutter/painting.dart';

import 'css_border.dart';
import 'css_box.dart';
import 'css_fragment.dart';
import 'css_ink.dart';
import 'css_layout.dart';
import 'css_layout_native.dart';
import 'css_limits.dart';
import 'css_record.dart';
import 'css_style.dart';
import 'css_value.dart';

const columnsTag = '#columns';
const stripTag = '#strip';

bool isColumned(CssStyle style) =>
    _set(style, 'column-count') || _set(style, 'column-width');

bool spansColumns(CssStyle style) =>
    !style.loose && !style.floats && style.str('column-span') == 'all';

bool _set(CssStyle style, String name) => style.map[name] is num;

final class ColumnStrip {
  ColumnStrip(this.width, this.gap, this.height, this.used, {this.turned});

  final double width;
  final double gap;
  final double height;
  final int used;
  final double? turned;

  int _at(double y) =>
      height > 0 ? ((y + 0.01) / height).floor().clamp(0, used - 1) : 0;

  double left(int column) {
    final along = column * (width + gap);
    return turned == null ? along : turned! - width - along;
  }

  Offset offset(int column) => Offset(left(column), -column * height);

  Offset shift(double y) => offset(_at(y));

  Offset moved = Offset.zero;

  final records = <int, Record>{};

  (int, int) span(Box strip, Box box) {
    final held = unsplit(strip, box, height) ?? box;
    final style = held.style;
    final by = style.str('position') != 'relative'
        ? 0
        : switch ((style.map['top'], style.map['bottom'])) {
            (final num top, _) => top,
            (_, final num bottom) => -bottom,
            _ => 0,
          };
    final top = held.global.dy - strip.global.dy - by;
    final first = _at(top);
    return (first, math.max(first, _at(top + held.size.height - 0.02)));
  }

  late final _band = () {
    final band = Box(
      '#band',
      const {},
      CssStyle(const {'overflow-x': 'hidden', 'overflow-y': 'hidden'}),
    )..size = Size(2e5, height);
    return band..owner = band;
  }();

  BoxClip band(int column) => (_band, Offset(-1e5, column * height));

  Rect around(Rect rect) {
    final last = math.max(_at(rect.top), _at(rect.bottom - 0.02));
    Rect? whole;
    for (var column = _at(rect.top); column <= last; column++) {
      final top = column * height;
      final piece = Rect.fromLTRB(
        rect.left,
        math.max(rect.top, top),
        rect.right,
        column == used - 1 ? rect.bottom : math.min(rect.bottom, top + height),
      ).shift(offset(column));
      whole = whole?.expandToInclude(piece) ?? piece;
    }
    return whole ?? rect;
  }

  Offset inside(Offset at) {
    final along = turned == null ? at.dx : turned! - at.dx;
    final column = ((along + gap / 2) / (width + gap)).floor().clamp(
      0,
      used - 1,
    );
    return at - offset(column);
  }

  bool holds(Offset at) => at.dy < height;
}

typedef _Shape = ({int count, double width, double gap});

_Shape _shapeOf(Box columns, double room) {
  final style = columns.parent!.style;
  final gap = switch (style.map['column-gap']) {
    null || 'normal' => style.fontSize,
    final given => resolve(given, room),
  };
  final (count, wide) = (style.map['column-count'], style.map['column-width']);
  var many = count is num ? count.toInt() : 1 << 16;
  if (wide is num) {
    final fits = ((room + gap) / (math.max(1, wide) + gap)).floor();
    many = math.min(many, math.max(1, fits));
  }
  many = math.max(1, many);
  return (
    count: many,
    width: math.max(0, (room - (many - 1) * gap) / many),
    gap: gap,
  );
}

void _limit(Box columns) {
  var depth = 0;
  for (Box? up = columns; up != null; up = up.parent) {
    if (up.tag == columnsTag && ++depth > maxColumnDepth) {
      throw const AppRefused('Its columns nest too deeply.');
    }
  }
}

Size layColumns(Box columns, LayoutHost host, double room, double? tall) {
  _limit(columns);
  final strip = columns.children.single;
  final layout = strip.layout ??= BoxLayout(strip, host);
  if (room < 0) {
    final style = columns.parent!.style;
    final wide = style.map['column-width'];
    final inner = layout.compute(room, maxContent, fit: true).width;
    if (room == minContent) {
      return Size(wide is num ? math.min(wide.toDouble(), inner) : inner, 0);
    }
    final asked = style.map['column-count'];
    final count = asked is num ? asked.toInt() : 1;
    final gap = _shapeOf(columns, 0).gap;
    final each = wide is num ? math.max(wide.toDouble(), 0.0) : inner;
    return Size(count * each + (count - 1) * gap, 0);
  }
  final (:count, :width, :gap) = _shapeOf(columns, room);
  final natural = layout.compute(width, maxContent, fresh: true).height;
  final fill = columns.parent!.style.str('column-fill') == 'auto';
  final Fragments cut;
  if (tall != null && tall > 0 && (fill || natural <= 0)) {
    cut = Fragments.of(strip, tall);
  } else {
    cut = balanced(strip, natural, count, tall);
  }
  cut.commit(host);
  final used = cut.height <= 0
      ? 1
      : math.max(1, ((cut.end - 0.01) / cut.height).ceil());
  if (used > maxColumns) {
    throw const AppRefused('It fills more than $maxColumns columns.');
  }
  strip
    ..anchor = columns
    ..pos = Offset.zero
    ..columns = ColumnStrip(
      width,
      gap,
      cut.height,
      used,
      turned: columns.parent!.style.rtl ? room : null,
    );
  final reach = used * (width + gap) - gap;
  columns.content = Size(math.max(room, reach), cut.height);
  return Size(room, cut.height);
}

void paintRules(Canvas canvas, AppInk ink, Offset at, Box strip) {
  final style = strip.parent!.parent!.style;
  final line = style.str('column-rule-style', 'none');
  if (line == 'none' || line == 'hidden') return;
  final wide = style.n('column-rule-width', 3);
  final strips = strip.columns!;
  final (columns, around) = (strip.parent!, strip.parent!.parent!);
  final tall = identical(around.children.last, columns)
      ? math.max(strips.height, around.contentRect.bottom - columns.pos.dy)
      : strips.height;
  final rule = CssStyle({
    'color': style.map['color'],
    'border-left-style': switch (line) {
      'inset' => 'ridge',
      'outset' => 'groove',
      _ => line,
    },
    'border-left-width': wide,
    'border-left-color': style.map['column-rule-color'] ?? style.map['color'],
  });
  for (var column = 1; column < strips.used; column++) {
    final edge = strips.turned == null
        ? strips.left(column) - strips.gap / 2
        : strips.left(column - 1) - strips.gap / 2;
    final middle = edge - wide / 2;
    final rect = at + Offset(middle, 0) & Size(wide, tall);
    drawBorders(canvas, ink, rule, RRect.fromRectAndRadius(rect, Radius.zero));
  }
}
