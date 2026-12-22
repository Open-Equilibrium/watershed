import 'dart:math' as math;

import 'package:flutter/widgets.dart' show StringCharacters;

import 'css_box.dart';
import 'css_break.dart';
import 'css_shape.dart';

const _slack = 0.01;

final class Unit {
  const Unit(
    this.piece, {
    this.from = 0,
    this.to = 0,
    this.width = 0,
    this.space = 0,
    this.ends = false,
    this.forced = false,
    this.tab = false,
  });

  final int piece;
  final int from;
  final int to;
  final double width;
  final double space;
  final bool ends;
  final bool forced;
  final bool tab;
}

typedef Sizes = double Function(int piece);
typedef Floating = double Function(
  int piece,
  int at,
  double x, {
  required bool filled,
});

final class Line {
  Line(this.units, this.width, {this.forced = false, this.left = 0, this.room});

  final List<Unit> units;
  final double width;
  final bool forced;
  final double left;
  final double? room;

  Line at(double left, double room) =>
      Line(units, width, forced: forced, left: left, room: room);
}

List<Unit> unitsOf(List<Piece> pieces, TextShaper shaper) {
  final chars = <(int, int, int)>[];
  for (final (index, piece) in pieces.indexed) {
    if (piece.kind != PieceKind.text && !piece.atomic) continue;
    var at = 0;
    for (final char in piece.text.runes) {
      chars.add((index, at, char));
      at += char > 0xffff ? 2 : 1;
    }
  }
  final units = <Unit>[];
  var next = 0;
  for (final (index, piece) in pieces.indexed) {
    if (!piece.fills) {
      units.add(Unit(index));
      continue;
    }
    final first = next;
    while (next < chars.length && chars[next].$1 == index) {
      next++;
    }
    if (piece.atomic) {
      units.add(Unit(index, ends: _opens(pieces, chars, next)));
      continue;
    }
    _split(pieces, index, chars, first, next, shaper, units);
  }
  return units;
}

void _split(
  List<Piece> pieces,
  int index,
  List<(int, int, int)> chars,
  int first,
  int last,
  TextShaper shaper,
  List<Unit> units,
) {
  final piece = pieces[index];
  final kept = piece.style.preserves(0x20);
  final shaped = shaper.shape(piece.text, piece.style);
  var start = first;
  int offset(int at) => at < last ? chars[at].$2 : piece.text.length;
  void end(int at, {bool ends = false}) {
    if (at <= start) return;
    var solid = at;
    if (!kept || !piece.style.nowrap) {
      while (solid > start && isBlank(chars[solid - 1].$3)) {
        solid--;
      }
    }
    units.add(
      Unit(
        index,
        from: offset(start),
        to: offset(at),
        width: shaped.between(offset(start), offset(solid)),
        space: shaped.between(offset(solid), offset(at)),
        ends: ends,
      ),
    );
    start = at;
  }

  for (var at = first; at < last; at++) {
    final char = chars[at].$3;
    if (char == 0x0a || char == 0x09 && kept) {
      end(at);
      units.add(
        Unit(
          index,
          from: offset(at),
          to: offset(at + 1),
          forced: char == 0x0a,
          tab: char == 0x09,
          ends: char == 0x09 && !piece.style.nowrap,
        ),
      );
      start = at + 1;
      continue;
    }
    if (_opens(pieces, chars, at + 1)) end(at + 1, ends: true);
  }
  end(last);
}

bool _opens(List<Piece> pieces, List<(int, int, int)> chars, int at) {
  if (at <= 0 || at >= chars.length) return false;
  final (piece, _, before) = chars[at - 1];
  final (other, _, after) = chars[at];
  final style = pieces[piece].style;
  if (style.nowrap) return false;
  if (!isBlank(before) && piece != other && pieces[other].style.nowrap) {
    return false;
  }
  return breaksBetween(
    before,
    after,
    earlier: at > 1 ? chars[at - 2].$3 : null,
    all: style.str('word-break') == 'break-all',
  );
}

final class LineBreaker {
  LineBreaker(this.pieces, this.shaper, this.sizes, List<Unit> units)
    : _units = [...units];

  final List<Piece> pieces;
  final TextShaper shaper;
  final Sizes sizes;
  final List<Unit> _units;

  double _wide(Unit unit, double x) {
    if (unit.tab) return tabAt(shaper, pieces[unit.piece].style, x);
    return switch (pieces[unit.piece].kind) {
      PieceKind.text => unit.width,
      _ => sizes(unit.piece),
    };
  }

  bool _tears(Unit unit, {required bool least}) {
    final piece = pieces[unit.piece];
    if (piece.kind != PieceKind.text || unit.tab || unit.forced) return false;
    if (piece.style.nowrap) return false;
    return piece.style.str('overflow-wrap') == 'anywhere' ||
        piece.style.str('word-break') == 'break-word' ||
        !least && piece.style.str('overflow-wrap') == 'break-word';
  }

  int _torn(Unit unit, double room, {required bool some}) {
    final piece = pieces[unit.piece];
    final shaped = shaper.shape(piece.text, piece.style);
    var at = unit.from;
    for (final part in piece.text.substring(unit.from, unit.to).characters) {
      final next = at + part.length;
      final fits = shaped.between(unit.from, next) <= room + _slack;
      if (!fits && (at > unit.from || !some)) break;
      at = next;
    }
    return at;
  }

  void _tear(int index, int at) {
    final unit = _units[index];
    final piece = pieces[unit.piece];
    final shaped = shaper.shape(piece.text, piece.style);
    final head = shaped.between(unit.from, at);
    _units
      ..[index] = Unit(
        unit.piece,
        from: unit.from,
        to: at,
        width: head,
        ends: true,
      )
      ..insert(
        index + 1,
        Unit(
          unit.piece,
          from: at,
          to: unit.to,
          width: unit.width - head,
          space: unit.space,
          ends: unit.ends,
        ),
      );
  }

  List<Line> lines(double room, {bool least = false, double indent = 0}) {
    final made = <Line>[];
    var start = 0;
    while (start < _units.length) {
      final before = start == 0 ? indent : 0.0;
      final end = _lineEnd(start, room, least: least, before: before);
      made.add(_line(start, end, before));
      start = end;
    }
    return made;
  }

  bool ends(int at) => at >= _units.length;

  (int, Line) next(int start, double room, double before, Floating floated) {
    final end = _lineEnd(
      start,
      room,
      least: false,
      before: before,
      floated: floated,
    );
    return (end, _line(start, end, before));
  }

  int _lineEnd(
    int start,
    double room, {
    required bool least,
    required double before,
    Floating? floated,
  }) {
    var wide = room;
    var x = before;
    var filled = false;
    int? fit;
    for (var at = start; at < _units.length; at++) {
      final unit = _units[at];
      final kind = pieces[unit.piece].kind;
      if (kind == PieceKind.float) {
        if (fit == at) fit = at + 1;
        if (floated != null) wide = floated(unit.piece, at, x, filled: filled);
        continue;
      }
      if (kind == PieceKind.close && fit == at) {
        fit = at + 1;
        x += _wide(unit, x);
        continue;
      }
      final long = _wide(unit, x);
      if (x + long > wide + _slack && !unit.forced) {
        if (fit != null) return fit;
        if (_tears(unit, least: least)) {
          final cut = _torn(unit, wide - x, some: !filled);
          if (cut <= unit.from) return at;
          if (cut < unit.to && unit.width > 0) {
            _tear(at, cut);
            return at + 1;
          }
        }
      }
      x += long + unit.space;
      filled = filled || pieces[unit.piece].fills;
      if (unit.forced) return _closed(at + 1);
      if (unit.ends) fit = at + 1;
    }
    return _units.length;
  }

  int _closed(int at) {
    var end = at;
    while (end < _units.length &&
        pieces[_units[end].piece].kind == PieceKind.close) {
      end++;
    }
    return end;
  }

  Line _line(int start, int end, double before) {
    final units = _units.sublist(start, end);
    for (var at = units.length - 1; at >= 0; at--) {
      final unit = units[at];
      final piece = pieces[unit.piece];
      if (!piece.fills || unit.forced) continue;
      if (unit.space > 0) {
        units[at] = Unit(
          unit.piece,
          from: unit.from,
          to: unit.to - _blanks(piece.text, unit),
          width: unit.width,
          ends: unit.ends,
        );
        if (unit.width == 0) continue;
      }
      break;
    }
    var x = before;
    for (final unit in units) {
      x += _wide(unit, x) + unit.space;
    }
    return Line(
      units,
      x,
      forced: units.any((unit) => unit.forced) || end == _units.length,
    );
  }

  int _blanks(String text, Unit unit) {
    var count = 0;
    while (unit.to - count > unit.from &&
        isBlank(text.codeUnitAt(unit.to - count - 1))) {
      count++;
    }
    return count;
  }

  static double widest(List<Line> lines) =>
      lines.fold(0, (most, line) => math.max(most, line.width));
}
