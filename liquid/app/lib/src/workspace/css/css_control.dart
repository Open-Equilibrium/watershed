import 'dart:math' as math;

import 'package:flutter/painting.dart';

import 'css_box.dart';
import 'css_inner.dart';
import 'css_kinds.dart';
import 'css_shape.dart';
import 'css_style.dart';
import 'css_value.dart';

enum Control {
  push,
  text,
  area,
  menu,
  list,
  moment,
  colour,
  tick,
  range,
  bar,
  size,
  editor,
  spin,
  cancel,
}

Control? controlOf(Box box) => switch (box.tag) {
  _ when box.presses && box.tag != 'summary' => Control.push,
  'textarea' => Control.area,
  'select' => box.lists ? Control.list : Control.menu,
  'progress' || 'meter' => Control.bar,
  sizeTag => Control.size,
  editorTag => Control.editor,
  spinTag => Control.spin,
  cancelTag => Control.cancel,
  'input' when box.isMoment => Control.moment,
  'input' when box.kind == 'color' => Control.colour,
  'input' when box.isField => switch (box.kind) {
    'checkbox' || 'radio' => Control.tick,
    'range' => Control.range,
    _ => Control.text,
  },
  _ => null,
};

String _look(CssStyle style) => style.str('appearance', 'none');

bool isNative(CssStyle style) => const {'auto', 'dark'}.contains(_look(style));

bool isDark(CssStyle style) => _look(style).endsWith('dark');

bool hasLook(CssStyle style) => !_look(style).startsWith('none');

const _aside = {'flex', 'inline-flex', 'grid', 'inline-grid'};

Json controlStyle(Box box, Control control) => {
  ...box.style.layout,
  if (control == Control.list && box.style.map['height'] == null)
    'height': _listHeight(box),
  if (control != Control.bar && !box.isPart) 'shrinks': true,
  if (control != Control.bar && control != Control.push && !box.isPart)
    'squeezes': true,
  if (switch (control) {
    Control.push => !_aside.contains(box.style.display),
    Control.text || Control.menu || Control.moment => true,
    _ => false,
  })
    'centers': true,
};

const _unmeasured = {
  'american typewriter',
  'cochin',
  'courier',
  'geneva',
  'gill sans',
  'helvetica',
  'hoefler text',
  'lucida grande',
  'marker felt',
  'monaco',
  'symbol',
  'times',
  'monospace',
  'sans-serif',
  'serif',
};

double _listHeight(Box box) {
  final style = box.style;
  final edges = style.str('box-sizing') != 'border-box'
      ? 0.0
      : style.borderWidths[1] +
            style.borderWidths[3] +
            resolve(style.map['padding-top'], 0) +
            resolve(style.map['padding-bottom'], 0);
  return number(box.props['rows'], 4) * (1.2 * style.fontSize + style.zoom) +
      edges;
}

double sizeOf(Box box) => math.max(1, number(box.props['size'], 20));

double lettersWide(
  CssStyle style,
  TextShaper shaper,
  double count, [
  double extra = 0,
]) {
  double wide(String text) =>
      shaper.shape(text, style).between(0, 1) - style.tracking;
  final family = '${style.list('font-family').firstOrNull}'.toLowerCase();
  if (_unmeasured.contains(family)) {
    return (wide('0') * count).ceilToDouble() + extra;
  }
  final letter = math.max(wide('x'), wide('x').roundToDouble());
  final widest = math.max(letter, shaper.strut(style).ascent);
  return extra > 0
      ? (letter * count).ceilToDouble() + extra
      : (letter * (count - 1) + widest).ceilToDouble();
}

double textHeight(CssStyle style, TextShaper shaper) =>
    math.max(shaper.lineHeight(style), shaper.strut(style).tall);

(Size, double) controlSize(Box box, Control control, TextShaper shaper) {
  final style = box.style;
  final strut = shaper.strut(style);
  switch (control) {
    case Control.text:
      final tall = textHeight(style, shaper);
      final wide = lettersWide(style, shaper, sizeOf(box));
      return (Size(wide, tall), textBaseline(tall, strut));
    case Control.area:
      final bar = style.scrollsY ? 16.0 * style.zoom : 0.0;
      final cols = math.max(1.0, number(box.props['cols'], 20));
      final wide = lettersWide(style, shaper, cols, bar);
      final rows = math.max(1, number(box.props['rows'], 2));
      return (Size(wide, shaper.lineHeight(style) * rows), -1);
    case Control.menu:
      final more = hasLook(style)
          ? const Offset(16, 2) * style.zoom
          : Offset.zero;
      var wide = 0.0;
      for (final option in optionsOf(box).where((option) => !option.heading)) {
        final text = '${option.inside ? '    ' : ''}${option.label}';
        wide = math.max(wide, shaper.shape(text, style).width);
      }
      final tall = hasLook(style)
          ? strut.ascent + strut.descent
          : shaper.lineHeight(style);
      final size = Size(wide.ceilToDouble(), tall) + more;
      return (size, more.dy / 2 + textBaseline(tall, strut));
    case Control.tick:
      return (hasLook(style) ? Size.square(13 * style.zoom) : Size.zero, -1);
    case Control.range:
      return (const Size(129, 16) * style.zoom, -1);
    case Control.size:
      return (Size(innerWidth(box, shaper), 0), -1);
    case Control.editor:
      final tall = textHeight(style, shaper);
      return (Size(0, tall), textBaseline(tall, strut));
    case Control.spin:
      return (Size(hasLook(style) ? 11 * style.zoom : 0, 0), -1);
    case Control.cancel:
      return (Size.square(hasLook(style) ? cancelSide(box) : 0), -1);
    case Control.push ||
        Control.bar ||
        Control.moment ||
        Control.colour ||
        Control.list:
      return (Size.zero, -1);
  }
}

double textBaseline(double tall, Shaped strut) =>
    ((tall - strut.ascent - strut.descent) / 2 + 1e-4).floorToDouble() +
    strut.ascent;

double? controlBaseline(Box box, Control control, TextShaper shaper) {
  switch (control) {
    case Control.tick when !hasLook(box.style):
      return null;
    case Control.tick || Control.range:
      return box.size.height;
    case Control.text || Control.menu || Control.editor:
      final (size, baseline) = controlSize(box, control, shaper);
      final inner = box.contentRect;
      return inner.top + (inner.height - size.height) / 2 + baseline;
    case Control.colour:
      final swatch = box.inside(swatchTag);
      if (swatch == null) return null;
      return (swatch.global - box.global).dy + swatch.size.height;
    case Control.push:
      return box.children.isEmpty ? box.contentRect.bottom : null;
    case _:
      return null;
  }
}

typedef Choice = ({
  String value,
  String label,
  bool off,
  bool heading,
  bool chosen,
  bool inside,
});

List<Choice> optionsOf(Box box) =>
    _choices((box.kit?['children'] as List?) ?? const []).toList();

Iterable<Choice> _choices(
  List<Object?> children, {
  bool off = false,
  bool inside = false,
}) sync* {
  for (final raw in children.whereType<Json>()) {
    final props = raw['props']! as Json;
    final inner = (raw['children'] as List?) ?? const [];
    final heading = raw['type'] == 'optgroup';
    final shut = off || props['disabled'] == true;
    final text = inner.where((part) => part is! Json).join().trim();
    if (!heading && raw['type'] != 'option') continue;
    yield (
      value: '${props['value'] ?? text}',
      label: '${props['label'] ?? text}',
      off: shut,
      heading: heading,
      chosen: props['checked'] == true,
      inside: inside,
    );
    if (heading) yield* _choices(inner, off: shut, inside: true);
  }
}

String labelOfChoice(Box box) =>
    optionsOf(box).where((option) => option.chosen).firstOrNull?.label ?? '';

enum Mark { good, fair, poor }

Mark markOf(Box box) {
  final least = number(box.props['min']);
  final most = math.max(least, number(box.props['max'], 1));
  double held(String name, double usual, double low) =>
      number(box.props[name], usual).clamp(low, most);
  final low = held('low', least, least);
  final high = held('high', most, low);
  final best = held('optimum', (least + most) / 2, least);
  final value = held('value', least, least);
  if (best < low) {
    return value <= low
        ? Mark.good
        : value <= high
        ? Mark.fair
        : Mark.poor;
  }
  if (best > high) {
    return value >= high
        ? Mark.good
        : value >= low
        ? Mark.fair
        : Mark.poor;
  }
  return value >= low && value <= high ? Mark.good : Mark.fair;
}

double shareOf(Box box) {
  final least = number(box.props['min']);
  final range = box.tag == 'input';
  final most = number(box.props['max'], range ? 100 : 1);
  if (most <= least) return 0;
  final middle = range ? (least + most) / 2 : least;
  final value = number(box.props['value'], middle);
  return ((value - least) / (most - least)).clamp(0.0, 1.0);
}
