import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/widgets.dart';

import 'css_fonts.dart';
import 'css_halves.dart';
import 'css_ink.dart';
import 'css_limits.dart';
import 'css_standing.dart';
import 'css_style.dart';
import 'css_symbols.dart';
import 'css_weight.dart';

const _probe = 1000.0;

typedef Glyph = ({double left, double right, bool upright, String sign});
typedef Metrics = ({double ascent, double descent, double gap, bool raised});

(double, double) _reach(Metrics font, double size) {
  var up = (font.ascent * size).roundToDouble();
  final down = (font.descent * size).roundToDouble();
  if (font.raised) up += (0.15 * (up + down)).roundToDouble();
  final gap = (font.gap * size).roundToDouble();
  final above = up + (gap / 2).floorToDouble();
  return (above, up + down + gap - above);
}

class Shaped {
  const Shaped._(
    this.text,
    this.paragraph, {
    required this.lead,
    required this.more,
    required this.size,
    required this.exactAscent,
    required this.exactDescent,
    required this.ascent,
    required this.descent,
    required this.gap,
    required this.baseline,
    required this.above,
    required this.below,
    required this.mixed,
  });

  factory Shaped(
    String text,
    ui.Paragraph paragraph,
    Metrics font,
    double size, {
    double lead = 0,
    Iterable<(ui.Paragraph, ui.Paint?)> more = const [],
    Iterable<(Metrics, double)> others = const [],
  }) {
    final descent = (font.descent * size).roundToDouble();
    var ascent = (font.ascent * size).roundToDouble();
    if (font.raised) ascent += (0.15 * (ascent + descent)).roundToDouble();
    var mixed = false;
    var (most, least) = _reach(font, size);
    for (final (other, scale) in others) {
      final (up, down) = _reach(other, size * scale);
      mixed = mixed || up > most || down > least;
      most = math.max(most, up);
      least = math.max(least, down);
    }
    return Shaped._(
      text,
      paragraph,
      lead: lead,
      more: more,
      size: size,
      exactAscent: font.ascent * size,
      exactDescent: font.descent * size,
      ascent: ascent,
      descent: descent,
      gap: font.gap * size,
      baseline: (paragraph.alphabeticBaseline + 0.5).floorToDouble(),
      above: most,
      below: least,
      mixed: mixed,
    );
  }

  final String text;
  final ui.Paragraph paragraph;
  final double lead;
  final double size;
  final Iterable<(ui.Paragraph, ui.Paint?)> more;
  final double exactAscent;
  double get letterAscent => ascent;
  final double exactDescent;
  final double ascent;
  final double descent;
  final double gap;

  double under(double size) => 0;

  final double baseline;
  final double above;
  final double below;
  final bool mixed;

  double get tall => ascent + descent + gap.roundToDouble();

  void paint(
    ui.Canvas canvas,
    ui.Offset start, [
    ui.Offset thrown = ui.Offset.zero,
  ]) {
    final at = start + thrown - ui.Offset(lead, baseline);
    canvas.drawParagraph(paragraph, at);
    for (final (words, over) in more) {
      final area = (at & ui.Size(words.longestLine, words.height)).inflate(
        size,
      );
      drawCoat(canvas, over, area, () => canvas.drawParagraph(words, at));
    }
  }

  Iterable<Glyph> glyphs(String words) sync* {
    for (var at = 0; at < words.length;) {
      final glyph = paragraph.getGlyphInfoAt(at);
      if (glyph == null) break;
      final range = glyph.graphemeClusterCodeUnitRange;
      at = math.max(at + 1, range.end);
      final sign = range.textInside(words);
      if (sign.trim().isEmpty) continue;
      final ui.Rect(:left, :right) = glyph.graphemeClusterLayoutBounds;
      if (right > left) {
        yield (left: left, right: right, upright: false, sign: sign);
      }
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
  final _shapes = <(String, CssStyle, double, ui.Color?, bool, bool), Shaped>{};

  final _standing =
      <(String, CssStyle, double, ui.Color?, bool, bool), Standing>{};

  double raised(double px, CssStyle style) {
    final slack = ink.fonts.isSystem(style.faces) ? 0.1 : 1e-3;
    return (px * 64 - slack).ceilToDouble() / 64;
  }

  double track(CssStyle style) {
    final family = ink.fonts.pick(style.faces, 0x20).families.first;
    return ink.fonts.track(family, style.fontSize / style.zoom) *
        style.fontSize;
  }

  String hyphen(CssStyle style) =>
      ink.fonts.hyphen(ink.fonts.pick(style.faces, 0x2010).families.first);

  final _metrics =
      <(String?, ui.FontWeight?, ui.FontStyle?, String), Metrics>{};
  final _drifts = <(double, double, ui.FontStyle?, String), double>{};

  void clear() {
    _shapes.clear();
    _standing.clear();
    _drifts.clear();
    _metrics.clear();
  }

  ui.Paragraph _set(Iterable<(String, TextStyle)> spans, {bool rtl = false}) {
    final way = rtl ? ui.TextDirection.rtl : ui.TextDirection.ltr;
    final builder = ui.ParagraphBuilder(
      ui.ParagraphStyle(textAlign: ui.TextAlign.left, textDirection: way),
    );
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
      if (pick.families.first == CssFonts.system &&
              (isPolytonic(code) || ink.fonts.tracksFor(code) != '') ||
          (metrics.ascent - own.ascent).abs() > 1e-3 ||
          (metrics.descent - own.descent).abs() > 1e-3) {
        found[code] = (metrics, pick.scale);
      }
    }
    return found;
  }

  (double, double) _drift(String text, CssStyle style, Set<int> strangers) {
    if (text.isEmpty || !ink.fonts.isSystem(style.faces)) return (0, 0);
    if (_drifts.length > maxShapes) _drifts.clear();
    bool odd(int code) => strangers.contains(code);
    final own = [
      for (final code in text.runes)
        if (!odd(code)) String.fromCharCode(code),
    ];
    final others = [
      for (final letter
          in strangers.isEmpty ? const <String>[] : text.characters)
        if (odd(letter.runes.first) && tracksOf(letter.runes.first) == indian)
          letter,
    ];
    double mean(List<String> letters, double units, {bool strange = false}) {
      final drifts = [
        for (final letter in letters)
          if (letter.codeUnitAt(0) > 0x20 && letter.codeUnitAt(0) <= 0x2100)
            _rounding(letter, style, units, strange: strange),
      ];
      return drifts.isEmpty
          ? 0
          : drifts.reduce((sum, one) => sum + one) / letters.length;
    }

    return (
      mean(own, CssFonts.systemUnits),
      mean(others, CssFonts.indianUnits, strange: true),
    );
  }

  double _rounding(
    String letter,
    CssStyle style,
    double units, {
    required bool strange,
  }) {
    final weight = style.n('font-weight', 400);
    final size = CssFonts.opticalSize(style.fontSize / style.zoom);
    return _drifts[(weight, size, style.slant, letter)] ??= () {
      final font = style
          .text(ink.fonts, code: letter.runes.first, strange: strange)
          .copyWith(fontSize: units, letterSpacing: 0, wordSpacing: 0);
      final wide = _set([(letter, font)])
          .getBoxesForRange(0, letter.length)
          .fold(0.0, (sum, box) => sum + box.right - box.left);
      return (wide.roundToDouble() - wide) / units;
    }();
  }

  TextSpan written(String text, CssStyle style, TextStyle look) {
    final strangers = _strangers(text, style).keys.toSet();
    return TextSpan(
      style: look,
      children: [
        for (final (part, font) in style.spans(
          text,
          ink.fonts,
          drift: _drift(text, style, strangers),
          strangers: strangers,
        ))
          TextSpan(
            text: part,
            style: font.copyWith(
              color: look.color,
              height: look.height,
              fontSize: math.max(font.fontSize!, look.fontSize!),
            ),
          ),
      ],
    );
  }

  Shaped shape(
    String text,
    CssStyle style, {
    double spread = 0,
    ui.Color? colour,
    bool stroked = false,
    bool rtl = false,
    ui.Paint? brush,
  }) {
    if (style.vertical) {
      Standing stand() => _stand(
        text,
        style,
        (text, style) => shape(
          text,
          style,
          spread: spread,
          colour: colour,
          stroked: stroked,
          rtl: rtl,
          brush: brush,
        ),
      );
      if (brush != null) return stand();
      if (_standing.length > maxShapes) _standing.clear();
      return _standing[(text, style, spread, colour, stroked, rtl)] ??= stand();
    }
    Shaped made() {
      final others = _strangers(text, style);
      final strangers = others.keys.toSet();
      final drift = _drift(text, style, strangers);
      final inks = brush != null || stroked
          ? const <Coat>[]
          : coatsOf(text, colour ?? style.inked);
      List<(String, TextStyle)> spansIn(ui.Color? colour, ui.Paint? brush) => [
        ...style.spans(
          rtl ? '$text\u200f' : text,
          ink.fonts,
          ink: colour,
          spread: spread,
          stroked: stroked,
          brush: brush,
          drift: drift,
          strangers: strangers,
        ),
      ];
      final spans = spansIn(inks.firstOrNull?.ink.color ?? colour, brush);
      return Shaped(
        text,
        _set(spans, rtl: rtl),
        _metricsOf(style),
        style.fontSize,
        lead: spans.first.$2.letterSpacing! / 2,
        more: [
          for (final (:ink, :over) in inks.skip(1))
            (_set(spansIn(null, ink), rtl: rtl), over),
        ],
        others: others.values,
      );
    }

    if (brush != null) return made();
    if (_shapes.length > maxShapes) _shapes.clear();
    return _shapes[(text, style, spread, colour, stroked, rtl)] ??= made();
  }

  Standing _stand(
    String text,
    CssStyle style,
    Shaped Function(String text, CssStyle style) lay,
  ) {
    final runs = <StandingRun>[];
    final halves = halved(text);
    var at = 0.0;
    final upright = style.str('text-orientation') == 'upright';
    for (final (from, to, stands) in standingRuns(text, upright: upright)) {
      final own = text.substring(from, to);
      final shaped = lay(own, stands ? style.upright : style.across);
      final (tall, rise) = stands ? _upright(own, style) : (0.0, 0.0);
      final less = stands && halves.contains(from)
          ? math.min(tall, style.fontSize) / 2
          : 0.0;
      final leads = opensWide(own.codeUnitAt(0));
      final wide = stands ? tall - less + style.tracking : shaped.width;
      runs.add((
        from: from,
        to: to,
        at: at,
        wide: wide,
        rise: leads ? rise - less : rise,
        upright: stands,
        shaped: shaped,
      ));
      at += wide;
    }
    return Standing(lay(text, style.across), runs);
  }

  (double, double) _upright(String cluster, CssStyle style) {
    final size = style.fontSize;
    final code = cluster.runes.first;
    Metrics of(int code) {
      final pick = ink.fonts.pick(style.faces, code);
      return _metricsOf(
        style.across,
        code: code,
        sample: pick.face != null
            ? ' '
            : code < 0x300
            ? String.fromCharCode(code)
            : _sample(code),
      );
    }

    final (own, kana) = (of(code), of(0x3042));
    final (up, down) = (
      (own.ascent * size).roundToDouble(),
      (own.descent * size).roundToDouble(),
    );
    final fonts = ink.fonts;
    final packed = fonts.pick(style.faces, code).face != null;
    final drawn = fonts.owns(style.faces, code);
    if (packed || drawn || !standsUp(code) && own != kana) {
      return (up + down, up);
    }
    final tall =
        size * fonts.tallness(style.faces, code, style.str('font-locale'));
    return (tall, tall / 2 + 0.38 * size);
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
