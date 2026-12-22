import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/painting.dart';

import 'css_fonts.dart';
import 'css_ink.dart';
import 'css_limits.dart';
import 'css_style.dart';
import 'css_weight.dart';

const _probe = 1000.0;

double _held(double size) => (size * 1024).floorToDouble() / 1024;

typedef Metrics = ({double ascent, double descent, double gap, bool raised});

(double, double) _reach(Metrics font, double given) {
  final size = _held(given);
  var up = (font.ascent * size).roundToDouble();
  final down = (font.descent * size).roundToDouble();
  if (font.raised) up += (0.15 * (up + down)).roundToDouble();
  final gap = (font.gap * size).roundToDouble();
  final above = up + (gap / 2).floorToDouble();
  return (above, up + down + gap - above);
}

final class Shaped {
  Shaped(
    this.text,
    this.paragraph,
    Metrics font,
    double size, {
    this.lead = 0,
    this.more = const [],
    Iterable<(Metrics, double)> others = const [],
  }) : exactAscent = font.ascent * size,
       exactDescent = font.descent * size,
       descent = (font.descent * _held(size)).roundToDouble(),
       gap = font.gap * size,
       baseline = (paragraph.alphabeticBaseline + 0.5).floorToDouble() {
    ascent = (font.ascent * _held(size)).roundToDouble();
    if (font.raised) ascent += (0.15 * (ascent + descent)).roundToDouble();
    var (most, least) = _reach(font, size);
    for (final (other, scale) in others) {
      final (up, down) = _reach(other, size * scale);
      mixed = mixed || up > most || down > least;
      most = math.max(most, up);
      least = math.max(least, down);
    }
    above = most;
    below = least;
  }

  final String text;
  final ui.Paragraph paragraph;
  final double lead;
  final Iterable<ui.Paragraph> more;
  final double exactAscent;
  final double exactDescent;
  late double ascent;
  final double descent;
  final double gap;
  final double baseline;
  late double above;
  late double below;
  bool mixed = false;

  double get tall => ascent + descent + gap.roundToDouble();

  void paint(ui.Canvas canvas, ui.Offset start) {
    final at = start - ui.Offset(lead, baseline);
    canvas.drawParagraph(paragraph, at);
    for (final over in more) {
      canvas.drawParagraph(over, at);
    }
  }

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

  double raised(double px, CssStyle style) {
    final slack = ink.fonts.isSystem(style.faces) ? 0.1 : 1e-3;
    return (px * 64 - slack).ceilToDouble() / 64;
  }

  String hyphen(CssStyle style) =>
      ink.fonts.hyphen(ink.fonts.pick(style.faces, 0x2010).families.first);

  final _shapes = <(String, CssStyle, double, ui.Color?, bool), Shaped>{};

  final _metrics =
      <(String?, ui.FontWeight?, ui.FontStyle?, String), Metrics>{};
  final _drifts = <(double, double, ui.FontStyle?, int), double>{};

  void clear() {
    _shapes.clear();
    _drifts.clear();
    _metrics.clear();
  }

  ui.Paragraph _set(Iterable<(String, TextStyle)> spans) {
    final builder = ui.ParagraphBuilder(ui.ParagraphStyle());
    for (final (text, font) in spans) {
      builder
        ..pushStyle(font.getTextStyle())
        ..addText(text)
        ..pop();
    }
    return builder.build()
      ..layout(const ui.ParagraphConstraints(width: double.infinity));
  }

  Metrics _measured(TextStyle font, [String sample = ' ']) =>
      _metrics[(
        font.fontFamily,
        font.fontWeight,
        font.fontStyle,
        sample,
      )] ??= () {
        final plain = TextStyle(
          fontFamily: font.fontFamily,
          fontFamilyFallback: font.fontFamilyFallback,
          fontWeight: font.fontWeight,
          fontStyle: font.fontStyle,
          fontVariations: font.fontVariations,
          fontSize: _probe,
        );
        final whole = _set([(sample, plain)]).computeLineMetrics().firstOrNull;
        final letters = _set([(sample, plain.copyWith(height: 1))])
            .getBoxesForRange(0, sample.length)
            .firstOrNull;
        if (whole == null || letters == null) {
          return (ascent: 0.0, descent: 0.0, gap: 0.0, raised: false);
        }
        final tall = whole.ascent + whole.descent;
        final all = (tall - letters.bottom + letters.top) / _probe;
        final gap = all < 1e-3 ? 0.0 : all;
        return (
          ascent: whole.ascent / _probe - gap / 2,
          descent: whole.descent / _probe - gap / 2,
          gap: gap,
          raised: CssFonts.raised.contains(font.fontFamily),
        );
      }();

  Metrics _metricsOf(
    CssStyle style, {
    int code = 0x20,
    bool emoji = false,
    String sample = ' ',
  }) {
    final font = style.text(ink.fonts, code: code, emoji: emoji);
    final face = ink.fonts.pick(style.faces, code, emoji: emoji).face;
    final own = _measured(font, sample);
    if (face == null) return own;
    double given(double? value, double measured) =>
        (value ?? measured) * face.adjust;
    return (
      ascent: given(face.ascent, own.ascent),
      descent: given(face.descent, own.descent),
      gap: given(face.gap, own.gap),
      raised: own.raised,
    );
  }

  static String _sample(int code) => switch (code) {
    0x23 || 0x2a || >= 0x30 && < 0x3a => '1\ufe0f\u20e3',
    >= 0x3400 && < 0xa000 => '水',
    >= 0xac00 && < 0xd7a4 => '한',
    >= 0x3040 && < 0x3100 => 'か',
    >= 0x1f1e6 && < 0x1f200 => '🇦🇹',
    _ => String.fromCharCode(code),
  };

  Map<int, (Metrics, double)> _strangers(String text, CssStyle style) {
    final found = <int, (Metrics, double)>{};
    final ranged = ink.fonts.ranged(style.faces);
    if (!ranged && !text.codeUnits.any((code) => code >= 0x300)) return found;
    if (_metrics.length > maxShapes) _metrics.clear();
    final own = _metricsOf(style);
    final codes = text.runes.toList();
    for (final (index, code) in codes.indexed) {
      final emoji = index + 1 < codes.length && codes[index + 1] == 0xfe0f;
      if (code < 0x300 && !emoji && !ranged || CssStyle.attached(code)) {
        continue;
      }
      if (found.containsKey(code)) continue;
      final pick = ink.fonts.pick(style.faces, code, emoji: emoji);
      final metrics = _metricsOf(
        style,
        code: code,
        emoji: emoji,
        sample: pick.face != null ? ' ' : _sample(code),
      );
      if ((metrics.ascent - own.ascent).abs() > 1e-3 ||
          (metrics.descent - own.descent).abs() > 1e-3) {
        found[code] = (metrics, pick.scale);
      }
    }
    return found;
  }

  double _drift(String text, CssStyle style) {
    if (text.isEmpty || !ink.fonts.isSystem(style.faces)) return 0;
    if (_drifts.length > maxShapes) _drifts.clear();
    final weight = style.n('font-weight', 400);
    final size = CssFonts.opticalSize(style.fontSize / style.zoom);
    TextStyle? font;
    var (all, count) = (0.0, 0);
    for (final code in text.runes) {
      count++;
      if (code <= 0x20 || code > 0x2100) continue;
      all += _drifts[(weight, size, style.slant, code)] ??= () {
        font ??= style
            .text(ink.fonts)
            .copyWith(
              fontSize: CssFonts.systemUnits,
              letterSpacing: 0,
              wordSpacing: 0,
            );
        final units = _set([(String.fromCharCode(code), font!)])
            .getBoxesForRange(0, 1)
            .fold(0.0, (sum, box) => sum + box.right - box.left);
        return (units.roundToDouble() - units) / CssFonts.systemUnits;
      }();
    }
    return all / count;
  }

  Shaped shape(
    String text,
    CssStyle style, {
    double spread = 0,
    ui.Color? colour,
    bool stroked = false,
    ui.Paint? brush,
  }) {
    Shaped made() {
      final strangers = _strangers(text, style);
      final drift = _drift(text, style);
      final inks = brush != null || stroked
          ? const <ui.Paint>[]
          : inksOf(colour ?? style.inked);
      List<(String, TextStyle)> spansIn(ui.Color? colour, ui.Paint? brush) => [
        ...style.spans(
          text,
          ink.fonts,
          ink: colour,
          spread: spread,
          stroked: stroked,
          brush: brush,
          drift: drift,
          strangers: strangers.keys.toSet(),
        ),
      ];
      final spans = spansIn(inks.firstOrNull?.color ?? colour, brush);
      return Shaped(
        text,
        _set(spans),
        _metricsOf(style),
        style.fontSize,
        lead: spans.first.$2.letterSpacing! / 2,
        more: [for (final ink in inks.skip(1)) _set(spansIn(null, ink))],
        others: strangers.values,
      );
    }

    if (brush != null) return made();
    if (_shapes.length > maxShapes) _shapes.clear();
    return _shapes[(text, style, spread, colour, stroked)] ??= made();
  }

  Shaped strut(CssStyle style) => shape('x', style);

  double lineHeight(CssStyle style) => style.lineHeight ?? strut(style).tall;
}

double tabAt(TextShaper shaper, CssStyle style, double x) {
  final space = shaper.shape(' ', style).between(0, 1);
  final (times, more) = switch (style.map['tab-size']) {
    [final num times, final num more] => (times.toDouble(), more.toDouble()),
    _ => (8.0, 0.0),
  };
  final stop = space * times + more;
  if (stop <= 0) return 0;
  final rest = stop - x % stop;
  return rest < space / 2 ? rest + stop : rest;
}
