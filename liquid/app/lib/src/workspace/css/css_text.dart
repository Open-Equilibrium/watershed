import 'dart:math' as math;

import 'package:flutter/painting.dart';

import 'css_background.dart';
import 'css_box.dart';
import 'css_decor.dart';
import 'css_filter.dart';
import 'css_ink.dart';
import 'css_line.dart';
import 'css_lines.dart';
import 'css_ruled.dart';
import 'css_shape.dart';
import 'css_space.dart';
import 'css_style.dart';
import 'css_value.dart';

final class _Fragments(final List<BoxPart> parts) {
  this {
    for (final part in parts) {
      _before[part] = _wide;
      _wide += part.rect.width;
    }
  }

  final _before = Map<BoxPart, double>.identity();
  var _wide = 0.0;

  ({List<BoxPart> parts, double before, double wide}) at(BoxPart part) =>
      (parts: parts, before: _before[part]!, wide: _wide);
}

final class TextInk(final TextShaper shaper) {
  AppInk get ink => shaper.ink;

  bool _within(Box text, Part part, Box owner) => identical(
    (part.piece < 0 ? text.parent! : text.drawn[part.piece].host).owner,
    owner,
  );

  void paint(Canvas canvas, Offset at, Box text, Box owner) {
    final lines = text.lines;
    if (lines == null) return;
    final pieces = text.drawn;
    final base = rulesAround(text.parent!);
    final open = Map<Box, BoxPart>.identity();
    final fragments = _fragments(text);
    late final inked = _rowsOf(text, (box) => box.style.clipsText);
    for (final (index, part) in lines.parts.indexed) {
      if (part is BoxPart) open[pieces[part.piece].host] = part;
      if (!_within(text, part, owner)) continue;
      switch (part) {
        case BoxPart():
          final box = pieces[part.piece].host;
          if (!box.visible) continue;
          if (inked[box] case final all?) {
            _inked(canvas, at, text, box, part, all, index);
          }
          if (fragments[box] case final all?) {
            _decor(canvas, at, text, box, part, all);
          }
        case TextPart():
          final host = part.ellipsis ? text.parent! : pieces[part.piece].host;
          if (!host.visible) continue;
          final rules = [...rulesOn(host, text), ...base];
          _along(canvas, at, text, part, (at) {
            if (text.selection != null && !part.ellipsis) {
              final range = text.selection![part.piece % text.pieces!.length];
              if (range != null &&
                  range.start < part.to &&
                  range.end > part.from) {
                double x(int index) =>
                    part.rect.left +
                    placeIn(
                      shaper,
                      pieces,
                      part,
                      index.clamp(part.from, part.to),
                    );
                canvas.drawRect(
                  Rect.fromPoints(
                    Offset(x(range.start), part.rect.top),
                    Offset(x(range.end), part.rect.bottom),
                  ).shift(at),
                  Paint()..color = const Color(0x803297fd),
                );
              }
            }
            final even = at + _level(text, part);
            _ruled(canvas, even, text, part, rules, open, through: false);
            final style = styleOf(text, part);
            _words(canvas, even, part, pieces, style);
            final mark = style.str('text-emphasis-style', 'none');
            if (mark != 'none') {
              _emphasis(canvas, even, part, pieces, style, mark);
            }
            _ruled(canvas, even, text, part, rules, open, through: true);
          });
        case AtomicPart() || SpotPart():
          break;
      }
    }
  }

  void _along(
    Canvas canvas,
    Offset at,
    Box text,
    Part part,
    void Function(Offset at) paint,
  ) {
    if (part.stood == null) return paint(at);
    canvas
      ..save()
      ..translate(at.dx + text.size.width, at.dy)
      ..rotate(math.pi / 2);
    paint(.zero);
    canvas.restore();
  }

  void outlines(Canvas canvas, Offset at, Box text, Box owner) {
    final pieces = text.drawn;
    for (final MapEntry(key: box, value: row) in _fragments(text).entries) {
      if (!box.visible || !identical(box.owner, owner)) continue;
      for (final part in row.parts) {
        assert(identical(pieces[part.piece].host, box), 'a part of its box');
        paintOutline(canvas, ink, _snapped(at, text, part.place), box);
      }
    }
  }

  Rect _snapped(Offset at, Box text, Rect rect) =>
      snapped(rect.shift(at), seatOf(text) - at);

  Map<Box, _Fragments> _fragments(Box text) =>
      _rowsOf(text, (box) => paintsOf(box.style) > 0, turned: true);

  static Map<Box, _Fragments> _rowsOf(
    Box text,
    bool Function(Box box) wanted, {
    bool turned = false,
  }) {
    final found = Map<Box, List<BoxPart>>.identity();
    for (final part in text.lines!.parts) {
      if (part is! BoxPart) continue;
      final box = text.drawn[part.piece].host;
      if (wanted(box)) found.putIfAbsent(box, () => []).add(part);
    }
    return .identity()..addAll({
      for (final MapEntry(key: box, value: parts) in found.entries)
        box: _Fragments(turned && box.style.rtl ? _backwards(parts) : parts),
    });
  }

  static List<BoxPart> _backwards(List<BoxPart> parts) {
    final lines = <List<BoxPart>>[];
    for (final part in parts) {
      final before = lines.lastOrNull?.last.rect;
      final (:left, :top) = (left: part.rect.left, top: part.rect.top);
      if (before != null && before.top == top && left >= before.right - 0.01) {
        lines.last.add(part);
      } else {
        lines.add([part]);
      }
    }
    return [for (final line in lines.reversed) ...line];
  }

  void _decor(
    Canvas canvas,
    Offset at,
    Box text,
    Box box,
    BoxPart part,
    _Fragments all,
  ) {
    if (all.parts.length == 1) {
      paintDecor(canvas, ink, _snapped(at, text, part.place), box);
      return;
    }
    _sliced(canvas, at, box, part, all, (whole) {
      paintDecor(canvas, ink, whole, box);
    });
  }

  void _sliced(
    Canvas canvas,
    Offset at,
    Box box,
    BoxPart part,
    _Fragments row,
    void Function(Rect whole) paint,
  ) {
    if (box.clones) return paint(part.place.shift(at));
    final (parts: all, :before, :wide) = row.at(part);
    final rect = part.place.shift(at);
    const far = 1e4;
    if (part.stood != null) {
      canvas
        ..save()
        ..clipRect(
          .fromLTRB(
            rect.left - far,
            identical(part, all.first) ? rect.top - far : rect.top,
            rect.right + far,
            identical(part, all.last) ? rect.bottom + far : rect.bottom,
          ),
        );
      paint(.fromLTWH(rect.left, rect.top - before, rect.width, wide));
      canvas.restore();
      return;
    }
    canvas
      ..save()
      ..clipRect(
        .fromLTRB(
          identical(part, all.first) ? rect.left - far : rect.left,
          rect.top - far,
          identical(part, all.last) ? rect.right + far : rect.right,
          rect.bottom + far,
        ),
      );
    paint(.fromLTWH(rect.left - before, rect.top, wide, rect.height));
    canvas.restore();
  }

  void _inked(
    Canvas canvas,
    Offset at,
    Box text,
    Box box,
    BoxPart part,
    _Fragments all,
    int index,
  ) {
    final seen = part.place.shift(at).inflate(1);
    canvas
      ..save()
      ..clipRect(seen)
      ..saveLayer(seen, Paint());
    stencil(canvas, at, text, within: box, line: index);
    canvas.saveLayer(seen, Paint()..blendMode = .srcIn);
    _sliced(canvas, at, box, part, all, (whole) {
      paintBackground(canvas, whole, box.style.shape(whole), box, ink);
    });
    canvas
      ..restore()
      ..restore()
      ..restore();
  }

  void stencil(Canvas canvas, Offset at, Box text, {Box? within, int? line}) {
    final pieces = text.drawn;
    final lines = text.lines;
    if (lines == null) return;
    for (final part in line == null ? lines.parts : lines.beside(line)) {
      if (part is! TextPart) continue;
      final host = part.ellipsis ? text.parent! : pieces[part.piece].host;
      if (!host.visible || within != null && !host.within(within)) {
        continue;
      }
      _along(canvas, at, text, part, (at) {
        _words(
          canvas,
          at + _level(text, part),
          part,
          pieces,
          styleOf(text, part),
          const Color(0xff000000),
        );
      });
    }
  }

  Offset _level(Box text, TextPart part) => part.stood == null
      ? Offset(0, level(seatOf(text).dy + part.baseline))
      : Offset(0, -level(seatOf(text).dx + text.size.width - part.baseline));

  void _words(
    Canvas canvas,
    Offset at,
    TextPart part,
    List<Piece> pieces,
    CssStyle style, [
    Color? colour,
    Offset thrown = .zero,
  ]) {
    if (colour == null) {
      for (final (thrown, blur, shade) in style.textShadows.reversed) {
        if (shade.a == 0) continue;
        void draw(Color colour) =>
            _words(canvas, at, part, pieces, style, colour, thrown);
        if (blur <= 0) {
          draw(shade);
          continue;
        }
        const solid = Color(0xff000000);
        final space = ink.upright(canvas.getTransform());
        final paint = Paint()
          ..imageFilter = shaded(blur, space)
          ..colorFilter = .mode(shade, .srcIn);
        for (final glyph in _glyphs(part, pieces, style, thrown)) {
          final place = glyph.shift(at);
          space.even(canvas, paint, place, () {
            canvas.clipRect(place);
            draw(solid);
            draw(solid);
          });
        }
      }
    }
    void draw({required bool stroked}) {
      final shaped = shaper.shape(
        part.text(pieces),
        style,
        spread: part.spread,
        rtl: part.rtl,
        colour: colour,
        stroked: stroked,
      );
      final from =
          at +
          Offset(
            part.rect.left + part.before + _lost(part, shaped),
            part.baseline,
          );
      shaped.paint(canvas, from + ink.eased(canvas.getTransform()), thrown);
    }

    if (style.strokeWidth <= 0) return draw(stroked: false);
    final first = style.list('paint-order').firstOrNull == 'stroke';
    draw(stroked: first);
    draw(stroked: !first);
  }

  void _emphasis(
    Canvas canvas,
    Offset at,
    TextPart part,
    List<Piece> pieces,
    CssStyle style,
    String mark,
  ) {
    final words = part.text(pieces);
    final shaped = shaper.shape(
      words,
      style,
      spread: part.spread,
      rtl: part.rtl,
    );
    final x =
        at.dx +
        part.rect.left +
        part.before +
        _lost(part, shaped) -
        shaped.lead;
    final size = style.fontSize;
    final y = at.dy + part.baseline - shaped.ascent - size * .2;
    final paint = Paint()
      ..color = colourOf(style.map['text-emphasis-color']) ?? style.colour;
    if (mark.startsWith('open')) {
      paint
        ..style = .stroke
        ..strokeWidth = size / 22;
    }
    final sesame =
        mark.endsWith('sesame') ||
        style.vertical && (mark == 'filled' || mark == 'open');
    final diameter = size * (mark.endsWith('dot') ? .2 : .32);
    for (final glyph in shaped.glyphs(words)) {
      final center = Offset(x + (glyph.left + glyph.right) / 2, y);
      if (sesame) {
        canvas
          ..save()
          ..translate(center.dx, center.dy)
          ..rotate(-math.pi / 4)
          ..drawOval(
            Rect.fromCenter(
              center: .zero,
              width: diameter * .5,
              height: diameter,
            ),
            paint,
          )
          ..restore();
      } else {
        canvas.drawCircle(center, diameter / 2, paint);
      }
    }
  }

  static double _lost(TextPart part, Shaped shaped) {
    if (!part.rtl || part.spread <= 0) return 0;
    final lost = part.rect.width - part.before - shaped.width;
    return lost > part.spread / 2 ? lost : 0;
  }

  List<Rect> _glyphs(
    TextPart part,
    List<Piece> pieces,
    CssStyle style,
    Offset thrown,
  ) {
    final words = part.text(pieces);
    final shaped = shaper.shape(
      words,
      style,
      spread: part.spread,
      rtl: part.rtl,
    );
    final from =
        part.rect.left + part.before + _lost(part, shaped) - shaped.lead;
    final (reach, y) = (style.fontSize * 2, part.baseline);
    final found = <Rect>[];
    for (final (:left, :right, :upright, sign: _) in shaped.glyphs(words)) {
      final by = upright ? Offset(thrown.dy, -thrown.dx) : thrown;
      final place = Rect.fromLTRB(left, y - reach, right, y + reach);
      found.add(place.translate(from + by.dx, by.dy));
    }
    if (found.isEmpty) return const [];
    found.sort((a, b) => a.left.compareTo(b.left));
    Rect wider(Rect rect, double left, double right) =>
        .fromLTRB(rect.left - left, rect.top, rect.right + right, rect.bottom);
    if (!ink.spendGlows(found.length)) {
      return [wider(found.first.expandToInclude(found.last), reach, reach)];
    }
    found.first = wider(found.first, reach, 0);
    found.last = wider(found.last, 0, reach);
    return found;
  }

  void _ruled(
    Canvas canvas,
    Offset at,
    Box text,
    TextPart part,
    List<Rule> rules,
    Map<Box, BoxPart> open, {
    required bool through,
  }) {
    for (final line in ruled(shaper, text, part, rules, open)) {
      if (line.through == through) _rule(canvas, at, text, part, line);
    }
  }

  void _rule(Canvas canvas, Offset at, Box text, TextPart part, Ruled line) {
    final (:style, :top, :thick, :over, :through) = line;
    final colour = colourOf(style.map['text-decoration-color']) ?? style.colour;
    final kind = style.str('text-decoration-style', 'solid');
    final rect = Rect.fromLTWH(
      part.rect.left,
      top,
      part.rect.width,
      thick,
    ).shift(at);
    final ground = at.dy + part.baseline;
    double whole(double y) => ground + (y - ground + 0.5).floorToDouble();
    final step = kind == 'double' ? thick + 1 : 0.0;
    final (high, low) = bandOf(line);
    final band = Rect.fromLTRB(
      rect.left,
      at.dy + high,
      rect.right,
      at.dy + math.max(low, top + thick),
    );
    void draw() {
      switch (kind) {
        case 'wavy':
          canvas
            ..save()
            ..clipRect(
              band
                  .inflate(thick * 2)
                  .intersect(Rect.fromLTRB(rect.left, -1e5, rect.right, 1e5)),
            );
          final wave = over ? 2 * thick + 1 : 0;
          _wave(canvas, rect, whole(rect.top - wave), thick, colour);
          canvas.restore();
        case 'dotted' || 'dashed':
          final y = whole(rect.top) + thick / 2;
          strokeLine(
            canvas,
            ink,
            Offset(rect.left, y),
            Offset(rect.right, y),
            colour,
            thick,
            kind,
          );
        default:
          for (final y in [
            rect.top,
            if (step > 0) rect.top + (over ? -step : step),
          ]) {
            canvas.drawRect(
              .fromLTWH(rect.left, whole(y), rect.width, thick.floorToDouble()),
              Paint()..color = colour,
            );
          }
      }
    }

    final words = part.text(text.drawn);
    if (through ||
        style.str('text-decoration-skip-ink') == 'none' ||
        !_reaches.hasMatch(words)) {
      return draw();
    }
    final reach = math.min(thick, 13.0);
    final rest = reach - reach.floorToDouble();
    final fine = (16 / band.height).clamp(1.0, 8.0);
    final tall = band.height * fine;
    final traced = Rect.fromLTRB(
      band.left - thick * 2,
      band.top - tall - 1,
      band.right + thick * 2,
      band.top + tall * 2 + 1,
    );
    canvas.saveLayer(traced, Paint());
    draw();
    canvas
      ..saveLayer(
        traced,
        Paint()
          ..blendMode = .dstOut
          ..colorFilter = _hard,
      )
      ..saveLayer(
        traced,
        Paint()
          ..imageFilter = .dilate(
            radiusX: reach.floorToDouble(),
            radiusY: tall.ceilToDouble(),
          ),
      )
      ..translate(0, band.top)
      ..scale(1, fine)
      ..translate(0, -band.top)
      ..clipRect(band);
    final pieces = text.drawn;
    final look = styleOf(text, part);
    if (_solid.hasMatch(words)) {
      canvas.clipPath(_open(at, part, words, look, band), doAntiAlias: false);
    }
    for (final aside in [-rest, if (rest > 0) rest]) {
      final place = at.translate(aside, 0);
      _words(canvas, place, part, pieces, look, const Color(0xff000000));
    }
    canvas
      ..restore()
      ..restore()
      ..restore();
  }

  Path _open(
    Offset at,
    TextPart part,
    String words,
    CssStyle style,
    Rect band,
  ) {
    final shaped = shaper.shape(
      words,
      style,
      spread: part.spread,
      rtl: part.rtl,
    );
    final from = at.dx + part.rect.left - shaped.lead;
    final slack = style.fontSize / 20;
    final (open, shut) = (Path(), Path());
    for (final (:left, :right, upright: _, :sign) in shaped.glyphs(words)) {
      final solid = _solid.hasMatch(sign);
      final cell = Rect.fromLTRB(
        from + left,
        band.top,
        from + right,
        band.bottom,
      ).inflate(solid ? slack : 0);
      (solid ? shut : open).addRect(cell);
    }
    return Path.combine(.difference, open, shut);
  }

  static const _hard = ColorFilter.matrix([
    ...[1, 0, 0, 0, 0],
    ...[0, 1, 0, 0, 0],
    ...[0, 0, 1, 0, 0],
    ...[0, 0, 0, 255, -127.5 * 255],
  ]);

  static const _solidLetters =
      r'[/\\_\p{Ideographic}\p{Emoji_Presentation}\u1100-\u11ff\u2e80-\u33ff'
      r'\ua960-\ua97f\uac00-\ud7ff\uf900-\ufaff\uff00-\uffef]';
  static final _solid = RegExp(_solidLetters, unicode: true);

  static final _reaches = RegExp(
    r'[^\sa-fh-ik-or-xzA-IK-PR-Z0-9.:!?*+\-=<>#%&~]',
  );

  void _wave(Canvas canvas, Rect rect, double top, double thick, Color colour) {
    final length = 1 + 2 * (2 * thick + 0.5).roundToDouble();
    final swing = 0.5 + (3 * thick + 0.5).roundToDouble();
    final path = Path()..moveTo(rect.left, top + thick + 1.5);
    for (var x = 0.0; x < rect.width && x < 1e4; x += length) {
      path.relativeCubicTo(length / 2, swing, length / 2, -swing, length, 0);
    }
    canvas.drawPath(
      path,
      Paint()
        ..color = colour
        ..style = .stroke
        ..strokeWidth = thick,
    );
  }
}
