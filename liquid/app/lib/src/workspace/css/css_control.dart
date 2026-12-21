import 'dart:math' as math;

import 'package:flutter/painting.dart';

import 'css_box.dart';
import 'css_kinds.dart';
import 'css_shape.dart';
import 'css_style.dart';
import 'css_value.dart';

enum Control { push, text, area, menu, tick, range, bar }

Control? controlOf(Box box) => switch (box.tag) {
  _ when box.presses && box.tag != 'summary' => Control.push,
  'textarea' => Control.area,
  'select' when !box.lists => Control.menu,
  'progress' || 'meter' => Control.bar,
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
  if (control != Control.bar) 'shrinks': true,
  if (control != Control.bar && control != Control.push) 'squeezes': true,
  if (switch (control) {
    Control.push => !_aside.contains(box.style.display),
    Control.text || Control.menu => true,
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

double _letters(CssStyle style, TextShaper shaper, int count, double extra) {
  double wide(String text) =>
      shaper.shape(text, style).between(0, 1) - style.n('letter-spacing');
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
      final wide = _letters(style, shaper, 20, 0);
      return (Size(wide, tall), textBaseline(tall, strut));
    case Control.area:
      final bar = style.scrollsY ? 16.0 : 0.0;
      final wide = _letters(style, shaper, 20, bar);
      final rows = math.max(1, number(box.props['rows'], 2));
      return (Size(wide, shaper.lineHeight(style) * rows), -1);
    case Control.menu:
      final more = hasLook(style) ? const Offset(16, 2) : Offset.zero;
      var wide = 0.0;
      for (final (_, label) in optionsOf(box)) {
        wide = math.max(wide, shaper.shape(label, style).width);
      }
      final tall = hasLook(style)
          ? strut.ascent + strut.descent
          : shaper.lineHeight(style);
      final size = Size(wide.ceilToDouble(), tall) + more;
      return (size, more.dy / 2 + textBaseline(tall, strut));
    case Control.tick:
      return (hasLook(style) ? const Size.square(13) : Size.zero, -1);
    case Control.range:
      return (const Size(129, 16), -1);
    case Control.push || Control.bar:
      return (Size.zero, -1);
  }
}

double textBaseline(double tall, Shaped strut) =>
    ((tall - strut.ascent - strut.descent) / 2).floorToDouble() + strut.ascent;

double? controlBaseline(Box box, Control control, TextShaper shaper) {
  switch (control) {
    case Control.tick when !hasLook(box.style):
      return null;
    case Control.tick || Control.range:
      return box.size.height;
    case Control.text || Control.menu:
      final (size, baseline) = controlSize(box, control, shaper);
      final inner = box.contentRect;
      return inner.top + (inner.height - size.height) / 2 + baseline;
    case Control.push:
      return box.children.isEmpty ? box.contentRect.bottom : null;
    case Control.area || Control.bar:
      return null;
  }
}

List<(String, String)> optionsOf(Box box) => [
  for (final raw in (box.kit!['children']! as List).whereType<Json>())
    () {
      final label = (raw['children']! as List).join().trim();
      return ('${(raw['props']! as Json)['value'] ?? label}', label);
    }(),
];

String chosenOf(Box box) =>
    '${box.props['value'] ?? optionsOf(box).firstOrNull?.$1 ?? ''}';

String labelOfChoice(Box box) {
  final chosen = chosenOf(box);
  final all = optionsOf(box).where((option) => option.$1 == chosen);
  return all.firstOrNull?.$2 ?? chosen;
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
