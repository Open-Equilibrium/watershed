import 'dart:math' as math;
import 'dart:ui' as ui;

import 'css_fonts.dart';
import 'css_ink.dart';
import 'css_limits.dart';
import 'css_style.dart';

double snapped(double px) => (px * 64 - 1e-3).ceilToDouble() / 64;

final class Shaped {
  Shaped(this.text, this.paragraph, {bool raised = false}) {
    final lines = paragraph.computeLineMetrics();
    if (lines.isEmpty) return;
    final line = lines.first;
    exactAscent = line.ascent;
    ascent = line.ascent.roundToDouble();
    descent = line.descent.roundToDouble();
    if (raised) ascent += (0.15 * (ascent + descent)).roundToDouble();
    baseline = paragraph.alphabeticBaseline;
    gap = math.max(0, line.height - line.ascent - line.descent);
  }

  final String text;
  final ui.Paragraph paragraph;
  double exactAscent = 0;
  double ascent = 0;
  double descent = 0;
  double baseline = 0;
  double gap = 0;

  double get tall => ascent + descent + gap.roundToDouble();

  double get width => between(0, text.length);

  double between(int from, int to) {
    if (from >= to) return 0;
    var width = 0.0;
    for (final box in paragraph.getBoxesForRange(from, to)) {
      width += box.right - box.left;
    }
    return width;
  }
}

final class TextShaper {
  TextShaper(this.ink);

  final AppInk ink;
  final _shapes = <(String, CssStyle, double, ui.Color?), Shaped>{};

  void clear() => _shapes.clear();

  Shaped shape(
    String text,
    CssStyle style, {
    double spread = 0,
    ui.Color? colour,
  }) {
    if (_shapes.length > maxShapes) _shapes.clear();
    return _shapes[(text, style, spread, colour)] ??= () {
      final font = style.text(ink.fonts, ink: colour, spread: spread);
      final builder = ui.ParagraphBuilder(ui.ParagraphStyle())
        ..pushStyle(font.getTextStyle())
        ..addText(text);
      final paragraph = builder.build()
        ..layout(const ui.ParagraphConstraints(width: double.infinity));
      final raised = CssFonts.raised.contains(font.fontFamily);
      return Shaped(text, paragraph, raised: raised);
    }();
  }

  Shaped strut(CssStyle style) => shape('x', style);

  double lineHeight(CssStyle style) => switch (style.lineHeight) {
    final times? => times * style.fontSize,
    null => strut(style).tall,
  };
}

double tabAt(TextShaper shaper, CssStyle style, double x) {
  final space = shaper.shape(' ', style).between(0, 1);
  final stop = space * 8;
  if (stop <= 0) return 0;
  final rest = stop - x % stop;
  return rest < space / 2 ? rest + stop : rest;
}
