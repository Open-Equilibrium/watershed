import 'package:flutter/painting.dart';

import 'families.dart';

const _sample = 'mmmmmmmmMMWli1O0@# fjord';
const _glyphs = ['i', 'M', 'W', '0', '@', '#', '.', ' '];
const _generics = ['Menlo', 'Times', 'Helvetica', 'DejaVu Sans', 'Arial'];

double _width(String text, List<String> families) {
  final painter = TextPainter(
    text: TextSpan(
      text: text,
      style: TextStyle(
        fontFamily: families.first,
        fontFamilyFallback: families,
      ),
    ),
    textDirection: .ltr,
  )..layout();
  final width = painter.width;
  painter.dispose();
  return width;
}

abstract final class FontProbe() {
  static bool Function(String family) installed = (family) =>
      Families.system.holds(family) &&
      _generics.any(
        (generic) =>
            _width(_sample, [family, generic]) != _width(_sample, [generic]),
      );

  static bool Function(String family) monospace = (family) {
    final widths = [
      for (final glyph in _glyphs) _width(glyph * 8, [family]),
    ];
    return widths.every((width) => (width - widths.first).abs() < 0.1);
  };
}
