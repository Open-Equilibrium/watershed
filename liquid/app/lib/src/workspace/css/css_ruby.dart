import 'dart:math' as math;

import 'package:flutter/painting.dart';

import 'css_box.dart';
import 'css_control.dart';
import 'css_inline.dart';
import 'css_lines.dart';
import 'css_ruled.dart';
import 'css_shape.dart';
import 'css_style.dart';
import 'css_value.dart';

const baseTag = '#base';

typedef Ruby = ({
  double before,
  double after,
  bool beneath,
  double base,
  double gap,
  double above,
  double below,
  double over,
  double under,
  double rise,
});

bool isRuby(Box box) => box.tag == rubyTag;

String? rubyAlign(Box block) => block.parent?.tag == rubyTag
    ? block.style.str('ruby-align', 'space-around')
    : null;

CssStyle _look(CssStyle around, String display) =>
    CssStyle({...around.inherited, 'display': display});

Box rubyOf(CssStyle around, void Function(Box base) fill, Box reading) {
  final base = Box(baseTag, const {}, _look(around, 'block'));
  fill(base);
  final made = Box(rubyTag, const {}, _look(around, 'inline-block'));
  final beneath = reading.base.str('ruby-position') == 'under';
  for (final part in beneath ? [base, reading] : [reading, base]) {
    part.parent = made;
    made.children.add(part);
  }
  return made;
}

String wordsOf(Box ruby) {
  final base = ruby.children.firstWhere((part) => part.tag == baseTag);
  final words = [
    for (final text in base.children)
      for (final piece in text.pieces ?? const <Piece>[]) piece.text,
  ].join().trim();
  return words.isEmpty ? '\ufffc' : words;
}

bool isWhole(Box block, TextShaper shaper) {
  final ruby = block.parent;
  if (ruby == null || !isRuby(ruby)) return false;
  Iterable<Piece> pieces(Box part) =>
      part.children.expand((text) => text.pieces ?? const []);
  final short = ruby.children.every(
    (part) =>
        pieces(part).fold(0, (sum, piece) => sum + piece.text.length) <=
        (part.tag == baseTag ? 4 : 8),
  );
  if (short) return true;
  final base = ruby.children.firstWhere((part) => part.tag == baseTag);
  return !base.children.any((text) {
    final units = unitsOf(text.pieces ?? const [], shaper, base.style);
    return units.take(math.max(0, units.length - 1)).any((unit) => unit.ends);
  });
}

Reach _reachOf(Box block, TextShaper shaper) {
  Reach? reach;
  final around = rulesAround(block);
  for (final text in block.children) {
    final open = Map<Box, BoxPart>.identity();
    for (final part in text.lines?.parts ?? const <Part>[]) {
      if (part is BoxPart) open[text.drawn[part.piece].host] = part;
      final baseline = switch (part) {
        TextPart(:final baseline) || AtomicPart(:final baseline) => baseline,
        _ => null,
      };
      if (baseline == null) continue;
      var (up, down) = reachIn(part, text.drawn, shaper);
      if (part is TextPart) {
        final host = part.ellipsis ? block : text.drawn[part.piece].host;
        final rules = [...rulesOn(host, text), ...around];
        for (final line in ruled(shaper, text, part, rules, open)) {
          final (top, bottom) = bandOf(line);
          up = math.min(up, top);
          down = math.max(down, bottom);
        }
      }
      reach = (
        up: math.max(reach?.up ?? 0, baseline - up),
        down: math.max(reach?.down ?? 0, down - baseline),
      );
    }
  }
  if (reach != null) return reach;
  final (above, below) = leading(shaper, block.style);
  return (up: above, down: below);
}

Reach reachOf(TextPart part, List<Piece> pieces, TextShaper shaper) {
  if (part.ellipsis) return (up: 0, down: 0);
  return shaper.reach(part.text(pieces), pieces[part.piece].style);
}

(double, double) reachIn(Part part, List<Piece> pieces, TextShaper shaper) {
  switch (part) {
    case TextPart(:final baseline):
      final (:up, :down) = reachOf(part, pieces, shaper);
      return (baseline - up, baseline + down);
    case AtomicPart(ruby: final ruby?, :final baseline, :final lift):
      return ruby.beneath
          ? (baseline - ruby.over, baseline + ruby.under + lift)
          : (baseline - ruby.over - lift, baseline + ruby.under);
    case AtomicPart(:final rect):
      return (rect.top, rect.bottom);
    case BoxPart() || SpotPart():
      return (.infinity, .negativeInfinity);
  }
}

double _spareUnder(Box text, TextShaper shaper) {
  final lines = text.flow?.latest;
  if (lines == null || lines.rows.isEmpty) return 0;
  final parts = lines.parts.getRange(lines.rows.last.part, lines.flowing);
  final low = parts.fold(
    0.0,
    (low, part) => math.max(low, reachIn(part, text.drawn, shaper).$2),
  );
  return low > 0 ? math.max(0, lines.height - low) : 0;
}

bool _plain(Box? box) =>
    box != null &&
    controlOf(box) == null &&
    const {'block', 'list-item'}.contains(box.style.display) &&
    !box.style.loose &&
    !box.style.floats &&
    !box.style.scrolls &&
    !box.style.str('overflow-x', 'visible').startsWith('hidden') &&
    !box.contains;

Box? _earlier(Box box) {
  Box? last;
  for (final child in box.parent?.children ?? const <Box>[]) {
    if (identical(child, box)) return last;
    if (!child.style.loose && !child.style.floats) last = child;
  }
  return null;
}

double _side(Box box, String name) => resolve(box.style.layout[name], 0);

double _tail(Box? box, TextShaper shaper) {
  if (box == null) return 0;
  if (box.isText) return _spareUnder(box, shaper);
  if (!_plain(box) || box.style.borderWidths[3] > 0) return 0;
  final last = _last(box);
  final padding = _side(box, 'padding-bottom');
  final margin = padding > 0 && last != null && !last.isText
      ? _side(last, 'margin-bottom')
      : 0.0;
  return math.max(0, padding + margin + _tail(last, shaper));
}

Box? _last(Box box) => box.children
    .where((child) => !child.style.loose && !child.style.floats)
    .lastOrNull;

bool _closed(Box box, int side) =>
    box.style.borderWidths[side] > 0 ||
    _side(box, 'padding-${sides[side]}') > 0;

double _marginBefore(Box block) {
  var (most, least) = (0.0, 0.0);
  void hold(double margin) {
    most = math.max(most, margin);
    least = math.min(least, margin);
  }

  hold(_side(block, 'margin-top'));
  var box = block;
  var before = _earlier(box);
  while (before == null) {
    final around = box.parent;
    if (around == null || !_plain(around) || _closed(around, 1)) break;
    if (around.parent?.style.lays ?? true) break;
    hold(_side(around, 'margin-top'));
    box = around;
    before = _earlier(box);
  }
  while (before != null && !before.isText) {
    hold(_side(before, 'margin-bottom'));
    if (!_plain(before) || _closed(before, 3)) break;
    before = _last(before);
  }
  return most + least;
}

double spareBefore(Box text, TextShaper shaper) {
  final before = _earlier(text);
  if (before != null) return _tail(before, shaper);
  final block = text.parent!;
  if (block.tag == baseTag || block.style.reads) return 0;
  final padding = _side(block, 'padding-top');
  final flows = _plain(block) && !(block.parent?.style.lays ?? true);
  if (!flows || block.style.borderWidths[1] > 0) return padding;
  return math.max(
    0,
    padding + _marginBefore(block) + _tail(_earlier(block), shaper),
  );
}

Ruby arrangeRuby(
  Box ruby,
  TextShaper shaper,
  double? Function(Box part) baselineIn, {
  required bool standing,
}) {
  final base = ruby.children.firstWhere((part) => part.tag == baseTag);
  final reading = ruby.children.firstWhere((part) => part.tag != baseTag);
  final beneath = identical(ruby.children.last, reading);
  final [own, more] = [
    for (final part in [base, reading]) _reachOf(part, shaper),
  ];
  double tall(Box part) => standing ? part.size.width : part.size.height;
  final wide = standing ? ruby.size.height : ruby.size.width;
  final edges =
      reading.padding +
      reading.border +
      .fromLTRB(
        _side(reading, 'margin-left'),
        _side(reading, 'margin-top'),
        _side(reading, 'margin-right'),
        _side(reading, 'margin-bottom'),
      );
  final (over, under) = standing
      ? (edges.right, edges.left)
      : (edges.top, edges.bottom);
  final (low, high) = (
    baselineIn(base) ?? tall(base),
    baselineIn(reading) ?? tall(reading),
  );
  final apart = beneath
      ? own.down + over + more.up
      : own.up + under + more.down;
  final by = beneath ? low + apart - high : high + apart - low;
  final (first, second) = beneath ? (base, reading) : (reading, base);
  final all = math.max(tall(first), by + tall(second));
  ruby.size = standing ? Size(all, wide) : Size(wide, all);
  void put(Box part, double down) => part.pos = standing
      ? Offset(all - down - tall(part), part.pos.dy)
      : Offset(part.pos.dx, down);
  final (before, after) = _laps(base, reading, wide);
  put(first, 0);
  put(second, by);
  return (
    before: before,
    after: after,
    beneath: beneath,
    base: beneath ? own.down : own.up,
    gap: beneath ? over + more.up : under + more.down,
    above: low,
    below: tall(base) - low,
    over: beneath ? own.up : apart + more.up + over,
    under: beneath ? apart + more.down + under : own.down,
    rise: beneath ? low : by + low,
  );
}

void lifted(Box ruby, Ruby made, double by, {required bool standing}) {
  final reading = ruby.children.firstWhere((part) => part.tag != baseTag);
  final down = made.beneath ? by : -by;
  reading.pos += standing ? Offset(-down, 0) : Offset(0, down);
}

(double, double) _laps(Box base, Box reading, double wide) {
  var (left, right) = (double.infinity, double.negativeInfinity);
  for (final text in base.children) {
    for (final part in text.lines?.parts ?? const <Part>[]) {
      if (part is TextPart || part is AtomicPart) {
        left = math.min(left, part.rect.left);
        right = math.max(right, part.rect.right);
      }
    }
  }
  final align = base.style.str('ruby-align');
  final none = base.style.str('ruby-overhang') == 'none';
  if (none || align == 'space-between' || !left.isFinite) return (0, 0);
  double lap(double inset) =>
      math.max(0, math.min(inset, reading.style.fontSize / 2));
  return (lap(left), lap(wide - right));
}

final class Lapping(
  final List<Piece> pieces,
  final (double, double) Function(int piece) lapsOf,
) {
  Piece? _before;
  double _wide = 0;
  double _due = 0;

  double back(Unit unit) {
    final piece = pieces[unit.piece];
    if (!piece.fills) return 0;
    final (before, wide, due) = (_before, _wide, _due);
    final same = identical(before, piece);
    _before = piece;
    _wide = _due = 0;
    if (before == null) {
      _wide = unit.width + unit.space;
      if (isRuby(piece.host)) _due = lapsOf(unit.piece).$2;
      return 0;
    }
    final larger = before.style.fontSize > piece.style.fontSize;
    if (piece.kind == .text) {
      _wide = (same ? wide : 0) + unit.width + unit.space;
      final fits = piece.style.fontSize <= before.style.fontSize;
      return fits && !unit.forced ? due : 0;
    }
    if (!isRuby(piece.host)) return 0;
    final (lap, next) = lapsOf(unit.piece);
    _due = next;
    return before.kind == .text && !larger ? math.min(lap, wide) : 0;
  }
}
