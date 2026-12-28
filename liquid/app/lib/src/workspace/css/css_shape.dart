import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/widgets.dart';

import 'css_fonts.dart';
import 'css_halves.dart';
import 'css_ink.dart';
import 'css_metered.dart';
import 'css_limits.dart';
import 'css_standing.dart';
import 'css_style.dart';
import 'css_symbols.dart';
import 'css_weight.dart';

const _probe = 1000.0;

typedef Reach = ({double up, double down});
typedef Glyph = ({double left, double right, bool upright, String sign});
typedef Metrics = ({double ascent, double descent, double gap, bool raised});

(double, double) _reach(Metrics font, double size) {
  var up = wholeOf(font.ascent * size);
  final down = wholeOf(font.descent * size);
  if (font.raised) up += (0.15 * (up + down)).roundToDouble();
  final gap = wholeOf(font.gap * size);
  final above = up + (gap / 2).floorToDouble();
  return (above, up + down + gap - above);
}

class const Shaped._(
  final String text,
  final ui.Paragraph paragraph, {
  required final double lead,
  required final Iterable<(ui.Paragraph, ui.Paint?)> more,
  required final double size,
  required final double exactAscent,
  required final double exactDescent,
  required final double ascent,
  required final double descent,
  required final double gap,
  required final double baseline,
  required final double above,
  required final double below,
  required final bool mixed,
}) {
  factory Shaped(
    String text,
    ui.Paragraph paragraph,
    Metrics font,
    double size, {
    double lead = 0,
    Iterable<(ui.Paragraph, ui.Paint?)> more = const [],
    Iterable<(Metrics, double)> others = const [],
  }) {
    final descent = wholeOf(font.descent * size);
    var ascent = wholeOf(font.ascent * size);
    if (font.raised) ascent += (0.15 * (ascent + descent)).roundToDouble();
    var mixed = false;
    var (most, least) = _reach(font, size);
    for (final (other, scale) in others) {
      final (up, down) = _reach(other, size * scale);
      mixed = mixed || up > most || down > least;
      most = math.max(most, up);
      least = math.max(least, down);
    }
    return ._(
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

  double get letterAscent => ascent;
  double under(double size) => 0;

  double get tall => ascent + descent + wholeOf(gap);

  void paint(ui.Canvas canvas, ui.Offset start, [ui.Offset thrown = .zero]) {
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

  Ruler ruler(CssStyle style) => Ruler(
    this,
    style.narrows ? const [] : paragraph.getBoxesForRange(0, text.length),
  );
}

final class Ruler(final Shaped _shaped, List<ui.TextBox> boxes) {
  this
    : _whole = boxes.length == 1 && boxes.single.direction == .ltr
          ? boxes.single
          : null;

  ui.TextBox? _whole;
  late double _x = _whole!.left;
  int _at = 0;

  (double, double) next(int from, int solid, int to) =>
      _known(from, solid, to) ??
      (_shaped.between(from, solid), _shaped.between(solid, to));

  (double, double)? _known(int from, int solid, int to) {
    final whole = _whole;
    if (whole == null || from >= to) return null;
    final left = from == _at && _parts(from) ? _x : null;
    final right = to == _shaped.text.length ? whole.right : null;
    final one = solid == from || solid == to;
    final tail = _edges(one ? from : solid, to, one ? left : null, right);
    if (tail == null) return null;
    final (near, far) = tail;
    _at = to;
    _x = far;
    if (solid == from) return (0, far - near);
    if (solid == to) return (far - near, 0);
    final head = _edges(from, solid, left, _parts(solid) ? near : null);
    if (head == null) return null;
    return (head.$2 - head.$1, far - near);
  }

  (double, double)? _edges(int from, int to, double? left, double? right) {
    if (left != null && right != null) return (left, right);
    final boxes = _shaped.paragraph.getBoxesForRange(from, to);
    if (boxes.length == 1) return (boxes.single.left, boxes.single.right);
    _whole = null;
    return null;
  }

  bool _parts(int at) {
    if (at == 0) return true;
    final text = _shaped.text;
    if (at >= text.length) return false;
    final (before, after) = (text.codeUnitAt(at - 1), text.codeUnitAt(at));
    return before < 0x300 &&
        after < 0x300 &&
        before != 0xad &&
        after != 0xad &&
        (before == 0x20 || after == 0x20);
  }
}

final class TextShaper(final AppInk ink) {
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
      <(String?, String?, ui.FontWeight?, ui.FontStyle?, String), Metrics>{};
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
      ui.ParagraphStyle(textAlign: .left, textDirection: way),
    );
    for (final (text, font) in spans) {
      builder
        ..pushStyle(font.getTextStyle())
        ..addText(text)
        ..pop();
    }
    final made = builder.build()
      ..layout(const ui.ParagraphConstraints(width: .infinity));
    final letters = spans.fold(0, (sum, span) => sum + span.$1.length);
    Work.weigh(made, letters ~/ 16);
    return made;
  }

  Metrics _measured(TextStyle font, [String sample = ' ']) =>
      _metrics[(
        font.fontFamily,
        font.fontFamilyFallback?.join(),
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
        final gap = all < 1e-3 ? 0.0 : shareOf(all);
        return (
          ascent: shareOf(whole.ascent / _probe - gap / 2),
          descent: shareOf(whole.descent / _probe - gap / 2),
          gap: gap,
          raised: CssFonts.raised.contains(font.fontFamily),
        );
      }();

  Metrics _metricsOf(
    CssStyle style, {
    CssFonts? lent,
    int code = 0x20,
    bool emoji = false,
    String sample = ' ',
  }) {
    final fonts = lent ?? ink.fonts;
    final font = style.text(fonts, code: code, emoji: emoji);
    final face = fonts.pick(style.faces, code, emoji: emoji).face;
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
    >= 0x1100 && < 0x1200 || >= 0xac00 && < 0xd7a4 => '한',
    >= 0x3040 && < 0x3100 => 'か',
    >= 0x1f1e6 && < 0x1f200 => '🇦🇹',
    _ => .fromCharCode(code),
  };

  Map<int, (Metrics, double)> _strangers(
    String text,
    CssStyle style,
    CssFonts fonts,
  ) {
    final found = <int, (Metrics, double)>{};
    final ranged = fonts.ranged(style.faces);
    if (!ranged && !text.codeUnits.any((code) => code >= 0x300)) return found;
    if (_metrics.length > maxShapes) _metrics.clear();
    final own = _metricsOf(style);
    final home = fonts.pick(style.faces, 0x20).families.first;
    final codes = text.runes.toList();
    late final lacking = fonts.lacking(style.faces, text);
    for (final (index, code) in codes.indexed) {
      final emoji = index + 1 < codes.length && codes[index + 1] == 0xfe0f;
      if (code < 0x300 && !emoji && !ranged || CssStyle.attached(code)) {
        continue;
      }
      if (found.containsKey(code)) continue;
      final pick = fonts.pick(style.faces, code, emoji: emoji);
      if (fonts.misses(pick.families, code) && lacking.contains(index)) {
        continue;
      }
      final metrics = _metricsOf(
        style,
        lent: fonts,
        code: code,
        emoji: emoji,
        sample: pick.face != null ? ' ' : _sample(code),
      );
      if (pick.families.first == CssFonts.system &&
              (isPolytonic(code) || fonts.tracksFor(code) != '') ||
          (metrics.ascent - own.ascent).abs() > 1e-3 ||
          (metrics.descent - own.descent).abs() > 1e-3) {
        final borrowed = pick.families.first == home;
        found[code] = (
          (
            ascent: metrics.ascent,
            descent: metrics.descent,
            gap: metrics.gap,
            raised: metrics.raised && !borrowed,
          ),
          pick.scale,
        );
      }
    }
    return found;
  }

  Drift _drift(String text, CssStyle style, Set<int> strangers) {
    final fonts = ink.fonts;
    final home = fonts.isSystem(style.faces);
    bool holds(int code) => strangers.contains(code)
        ? fonts.pick(style.faces, code).families.first == CssFonts.system &&
              fonts.tracksFor(code) == ''
        : home;
    final own = home || strangers.isNotEmpty
        ? [
            for (final code in text.runes)
              if (holds(code) && !isJoined(code)) String.fromCharCode(code),
          ]
        : const <String>[];
    if (own.isEmpty && !home) return undrifted;
    if (_drifts.length > maxShapes) _drifts.clear();
    final drifts = [
      for (final letter in own)
        if (letter.codeUnitAt(0) > 0x20 && letter.codeUnitAt(0) <= 0x2100)
          _rounding(letter, style, CssFonts.systemUnits, strange: false),
    ];
    return (
      drifts.isEmpty ? 0 : drifts.reduce((sum, one) => sum + one) / own.length,
      (letter) => _rounding(letter, style, CssFonts.indianUnits, strange: true),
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
      double wide(String part) =>
          _set([(part, font)])
              .getBoxesForRange(0, part.length)
              .fold(0.0, (sum, box) => sum + box.right - box.left);
      final whole = wide(letter);
      final base = String.fromCharCode(letter.runes.first);
      final parts = letter.runes.length > 1 && isSigned(letter)
          ? wide(base)
          : 0.0;
      return (_whole(parts) + _whole(whole - parts) - whole) / units;
    }();
  }

  static double _whole(double units) => (units + 1 / 64).roundToDouble();

  TextSpan written(String text, CssStyle style, TextStyle look) {
    final fonts = ink.fonts.lending(style.faces, text);
    final strangers = _strangers(text, style, fonts).keys.toSet();
    return TextSpan(
      style: look,
      children: [
        for (final (part, font) in style.spans(
          text,
          fonts,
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
      final fonts = ink.fonts.lending(style.faces, text);
      final others = _strangers(text, style, fonts);
      final strangers = others.keys.toSet();
      final drift = _drift(text, style, strangers);
      final inks = brush != null || stroked
          ? const <Coat>[]
          : coatsOf(text, colour ?? style.inked);
      List<(String, TextStyle)> spansIn(ui.Color? colour, ui.Paint? brush) => [
        ...style.spans(
          rtl ? '$text\u200f' : text,
          fonts,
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
        CssFonts.cast(style.fontSize),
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
      final less =
          stands &&
              halves.contains(from) &&
              CssFonts.halves(
                ink.fonts.pick(style.faces, own.codeUnitAt(0)).families.first,
              )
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
    final size = CssFonts.cast(style.fontSize);
    final code = cluster.runes.first;
    Metrics of(int code) {
      final pick = ink.fonts.pick(style.faces, code);
      return _metricsOf(
        style.across,
        code: code,
        sample: pick.face != null
            ? ' '
            : code < 0x300
            ? .fromCharCode(code)
            : _sample(code),
      );
    }

    final (own, kana) = (of(code), of(0x3042));
    final (up, down) = (
      wholeOf(own.ascent * size),
      wholeOf(own.descent * size),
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

  Reach reach(String text, CssStyle style) {
    final own = strut(style);
    final fonts = ink.fonts.lending(style.faces, text);
    final strangers = _strangers(text, style, fonts);
    var (up, down) = (0.0, 0.0);
    String first(int code) => fonts.pick(style.faces, code).families.first;
    final home = first(0x20);
    void hold(int code, Metrics font, double scale) {
      final family = first(code);
      final borrowed = strangers.containsKey(code) && family == home;
      final share = style.vertical
          ? 0.5
          : (borrowed ? null : CssFonts.topOf(family)) ??
                font.ascent / (font.ascent + font.descent);
      final size = CssFonts.cast(style.fontSize) * scale;
      double whole(double part) => (size * part - 1e-3).ceilToDouble();
      up = math.max(up, whole(share));
      down = math.max(down, whole(1 - share));
    }

    if (text.runes.any((code) => code > 0x20 && !strangers.containsKey(code))) {
      hold(0x20, _metricsOf(style), 1);
    }
    for (final MapEntry(key: code, value: (font, scale)) in strangers.entries) {
      hold(code, font, scale);
    }
    return (up: math.min(up, own.ascent), down: math.min(down, own.descent));
  }

  double lineHeight(CssStyle style) {
    if (style.lineHeight case final height? when !style.reads) return height;
    final strut = this.strut(style);
    return style.reads ? strut.ascent + strut.descent : strut.tall;
  }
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
