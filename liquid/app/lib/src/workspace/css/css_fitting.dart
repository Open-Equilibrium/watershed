import 'dart:math' as math;

import 'package:flutter/painting.dart';

import 'css_box.dart';
import 'css_control.dart';
import 'css_kinds.dart';
import 'css_layout_native.dart';
import 'css_shape.dart';

bool _fits(Box box) =>
    box.style.str('field-sizing') == 'content' &&
    const {Control.text, Control.area}.contains(controlOf(box));

String? fittedWords(Box box) {
  if (!_fits(box)) return null;
  final value = '${box.props['value'] ?? ''}';
  if (value.isEmpty) return '${box.props['placeholder'] ?? ''}';
  return box.kind == 'password' ? '•' * value.length : value;
}

Size? fittedSize(Box box, TextShaper shaper, double known, double room) {
  final words = fittedWords(box);
  if (words == null) return null;
  final style = box.style;
  final parts = room == minContent && known < 0
      ? words.split(RegExp(r'\s'))
      : words.split('\n');
  final wide = words.isEmpty
      ? style.zoom
      : parts
            .map((part) => shaper.shape(part, style).width)
            .reduce(math.max)
            .ceilToDouble();
  if (box.tag != 'textarea') return Size(wide, textHeight(style, shaper));
  final width = known >= 0
      ? known
      : room >= 0
      ? math.min(wide, room)
      : wide;
  final tall = shaper.lineHeight(style);
  final painter = TextPainter(
    text: TextSpan(
      text: words,
      style: style.text(shaper.ink.fonts, height: tall / style.fontSize),
    ),
    textDirection: TextDirection.ltr,
  )..layout(maxWidth: width + 0.01);
  final lines = math.max(1, painter.computeLineMetrics().length);
  painter.dispose();
  return Size(width, tall * lines);
}
