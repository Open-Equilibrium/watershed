import 'dart:ui' as ui;

import 'package:flutter/painting.dart';

import 'css_fonts.dart';
import 'css_ink.dart';
import 'css_limits.dart';
import 'css_style.dart';

const _probe = 1000.0;

double snapped(double px) => (px * 64 - 1e-3).ceilToDouble() / 64;

final class Shaped {
  Shaped(this.text, this.paragraph, {bool raised = false, this.gap = 0}) {
    final lines = paragraph.computeLineMetrics();
    if (lines.isEmpty) return;
    final line = lines.first;
    exactAscent = line.ascent - gap / 2;
    ascent = exactAscent.roundToDouble();
    descent = (line.descent - gap / 2).roundToDouble();
    if (raised) ascent += (0.15 * (ascent + descent)).roundToDouble();
    baseline = paragraph.alphabeticBaseline;
  }

  final String text;
  final ui.Paragraph paragraph;
  double exactAscent = 0;
  double ascent = 0;
  double descent = 0;
  double baseline = 0;
  final double gap;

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

  final _gaps = <(String?, ui.FontWeight?, ui.FontStyle?), double>{};

  void clear() {
    _shapes.clear();
    _gaps.clear();
  }

  ui.Paragraph _set(String text, TextStyle font) =>
      (ui.ParagraphBuilder(ui.ParagraphStyle())
            ..pushStyle(font.getTextStyle())
            ..addText(text))
          .build()
        ..layout(const ui.ParagraphConstraints(width: double.infinity));

  double _gapOf(TextStyle font) =>
      _gaps[(font.fontFamily, font.fontWeight, font.fontStyle)] ??= () {
        final plain = TextStyle(
          fontFamily: font.fontFamily,
          fontFamilyFallback: font.fontFamilyFallback,
          fontWeight: font.fontWeight,
          fontStyle: font.fontStyle,
          fontVariations: font.fontVariations,
          fontSize: _probe,
        );
        final whole = _set('x', plain).computeLineMetrics().firstOrNull;
        final letters = _set(
          'x',
          plain.copyWith(height: 1),
        ).getBoxesForRange(0, 1).firstOrNull;
        if (whole == null || letters == null) return 0.0;
        final tall = whole.ascent + whole.descent;
        final gap = (tall - letters.bottom + letters.top) / _probe;
        return gap < 1e-3 ? 0.0 : gap;
      }();

  Shaped shape(
    String text,
    CssStyle style, {
    double spread = 0,
    ui.Color? colour,
  }) {
    if (_shapes.length > maxShapes) _shapes.clear();
    return _shapes[(text, style, spread, colour)] ??= () {
      final font = style.text(ink.fonts, ink: colour, spread: spread);
      final raised = CssFonts.raised.contains(font.fontFamily);
      final gap = _gapOf(font) * font.fontSize!;
      return Shaped(text, _set(text, font), raised: raised, gap: gap);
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
