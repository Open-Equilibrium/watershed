import 'dart:math' as math;

import 'package:flutter/widgets.dart' show CharacterRange, StringCharacters;

import 'css_bidi.dart';
import 'css_box.dart';
import 'css_break.dart';
import 'css_halves.dart';
import 'css_hyphens.dart';
import 'css_ruby.dart';
import 'css_shape.dart';
import 'css_style.dart';
import 'css_symbols.dart';
import 'css_value.dart';

const _slack = 0.01;
const _context = 32;
const _ligature = 3;

final class const Unit(
  final int piece, {
  final int from = 0,
  final int to = 0,
  final double width = 0,
  final double space = 0,
  final bool ends = false,
  final bool forced = false,
  final bool tab = false,
  final double kern = 0,
  final double dash = 0,
  final bool guessed = false,
  final bool closing = false,
  final String sign = '',
  final int level = 0,
  final bool back = false,
  final bool hangs = false,
  final bool torn = false,
  final double lapped = 0,
  final int lead = 0,
  final int? gaps,
  final double begins = 0,
  final int begun = 0,
}) {
  Unit _but({
    int? from,
    int? to,
    double? width,
    double? space,
    bool? ends,
    double? kern,
    double? dash,
    bool closing = false,
    String? sign,
    bool hangs = false,
    bool torn = false,
    double? lapped,
  }) => Unit(
    piece,
    from: from ?? this.from,
    to: to ?? this.to,
    width: width ?? this.width,
    space: space ?? this.space,
    ends: ends ?? this.ends,
    forced: forced,
    tab: tab,
    kern: kern ?? this.kern,
    dash: dash ?? this.dash,
    guessed: guessed,
    closing: closing || this.closing,
    sign: sign ?? this.sign,
    level: level,
    back: back,
    hangs: hangs,
    torn: torn || this.torn,
    lapped: lapped ?? this.lapped,
    begins: begins,
    begun: from == null ? begun : 0,
  );

  Unit piecemeal(
    int from,
    int to,
    double width, {
    required bool last,
    required int lead,
    required int gaps,
  }) => Unit(
    piece,
    from: from,
    to: to,
    width: width,
    space: last ? space : 0,
    ends: ends,
    sign: last ? sign : '',
    level: level,
    hangs: last && hangs,
    lapped: from == this.from ? lapped : 0,
    lead: lead,
    gaps: gaps,
  );

  Unit moved(int by) => Unit(
    piece + by,
    from: from,
    to: to,
    width: width,
    space: space,
    ends: ends,
    forced: forced,
    tab: tab,
    kern: kern,
    dash: dash,
    guessed: guessed,
    closing: closing,
    sign: sign,
    level: level,
    back: back,
  );

  Unit withDash(String sign) => _but(width: width + dash, dash: 0, sign: sign);

  Unit kerned(double kern) => space > 0
      ? _but(space: space + kern)
      : _but(width: width + kern, kern: kern);

  Unit asClosing() => _but(closing: true);
}

typedef Sizes = double Function(int piece);
typedef Floating = double Function(
  int piece,
  int at,
  double x, {
  required bool filled,
});

final class Line(
  final List<Unit> units,
  final double width, {
  final bool forced = false,
  final double left = 0,
  final double? room,
  final bool back = false,
}) {
  double get hung =>
      units.fold(0, (sum, unit) => sum + (unit.hangs ? unit.space : 0));

  bool get turned => back || units.any((unit) => unit.level > 0);

  Line at(double left, double room) =>
      Line(units, width, forced: forced, left: left, room: room, back: back);
}

bool _spaced(Piece? before, Piece piece) =>
    piece.text.startsWith(' ') &&
    !piece.style.preserves(0x20) &&
    (before == null ||
        !before.atomic &&
            !before.style.preserves(0x20) &&
            (before.text.endsWith(' ') || before.text.endsWith('\n')));

List<Unit> unitsOf(List<Piece> pieces, TextShaper shaper, CssStyle base) {
  final levels = Levels.of(pieces, base);
  final chars = <(int, int, int)>[];
  Piece? before;
  for (final (index, piece) in pieces.indexed) {
    if (!piece.fills) continue;
    var at = _spaced(before, piece) ? 1 : 0;
    before = piece;
    for (final char in piece.text.runes.skip(at)) {
      chars.add((index, at, char));
      at += char > 0xffff ? 2 : 1;
    }
  }
  final text = _Text(pieces, chars);
  final units = <Unit>[];
  var next = 0;
  final back = base.rtl && base.str('unicode-bidi') != 'plaintext';
  var lead = 0.0;
  for (final (index, piece) in pieces.indexed) {
    if (!piece.fills) {
      units.add(Unit(index, back: piece.kind == .spot && back));
      continue;
    }
    final first = next;
    while (next < chars.length && chars[next].$1 == index) {
      next++;
    }
    if (piece.atomic) {
      units.add(
        Unit(
          index,
          ends: text.opens(next),
          level: levels?.at(index, 0) ?? 0,
          back: levels?.back(index, 0) ?? false,
        ),
      );
      continue;
    }
    if (first == next && piece.text.isNotEmpty) {
      units.add(Unit(index));
      continue;
    }
    if (piece.style.combined) {
      units.add(
        Unit(
          index,
          to: piece.text.length,
          width: piece.style.fontSize,
          ends: text.opens(next),
        ),
      );
      lead = 0;
      continue;
    }
    lead = _split(text, index, first, next, shaper, units, levels, lead);
  }
  _keepLastWord(units);
  return units;
}

void _keepLastWord(List<Unit> units) {
  var first = units.length;
  while (first > 0) {
    final unit = units[first - 1];
    if (unit.forced || unit.ends && !unit.guessed) break;
    first--;
  }
  if (first == units.length || units[first].from == 0) return;
  final piece = units[first].piece;
  for (var at = first; at < units.length && units[at].piece == piece; at++) {
    if (units[at].guessed) units[at] = units[at].asClosing();
  }
}

int _ahead(String text, int from, int count) {
  final range = CharacterRange.at(text, from)..moveNext(count);
  return range.stringBeforeLength + range.current.length;
}

int _begun(String text, int from, int to) =>
    to - from <= _ligature ? to : math.min(_ahead(text, from, _ligature), to);

final class _Clusters(final String text) {
  late final _at = text.characters.iterator;

  int _end(CharacterRange range) => text.length - range.stringAfterLength;

  int begun(int from, int to) {
    if (to - from <= _ligature) return to;
    while (_end(_at) < from) {
      _at.moveNext();
    }
    if (_end(_at) >= to) return to;
    return math.min(_end(_at.copy()..moveNext(_ligature)), to);
  }
}

double _split(
  _Text text,
  int index,
  int first,
  int last,
  TextShaper shaper,
  List<Unit> units,
  Levels? levels,
  double led,
) {
  final _Text(:pieces, :chars) = text;
  final piece = pieces[index];
  final kept = piece.style.preserves(0x20);
  final shaped = shaper.shape(piece.text, piece.style);
  final clusters = _Clusters(piece.text);
  var start = first;
  int offset(int at) => at < last ? chars[at].$2 : piece.text.length;
  int level(int at) => levels?.at(index, offset(at)) ?? 0;
  bool back(int at) => levels?.back(index, offset(at)) ?? false;
  void end(int at, {bool ends = false, double dash = 0, bool guessed = false}) {
    if (at <= start) return;
    var solid = at;
    if (!kept || !piece.style.nowrap) {
      while (solid > start && isBlank(chars[solid - 1].$3)) {
        solid--;
      }
    }
    final (from, to, end) = (offset(start), offset(at), offset(solid));
    final width = shaped.between(from, end);
    final opens = from > 0 && (units.last.ends || units.last.forced);
    final begun = opens ? clusters.begun(from, to) : 0;
    units.add(
      Unit(
        index,
        from: from,
        to: to,
        width: width,
        space:
            shaped.between(end, to) +
            (start == first && solid == first ? led : 0),
        ends: ends,
        dash: dash,
        guessed: guessed,
        level: level(start),
        back: back(start),
        begins: begun == end ? width : shaped.between(from, begun),
        begun: begun,
      ),
    );
    start = at;
  }

  final hyphens = piece.style.nowrap
      ? 'none'
      : piece.style.str('hyphens', 'manual');
  final dash = hyphens == 'none' || !_soft(piece.text, hyphens)
      ? 0.0
      : shaper.shape(shaper.hyphen(piece.style), piece.style).width;
  double dashAt(int at) {
    var near = at;
    while (near > first &&
        at - near < _context &&
        !isBlank(chars[near - 1].$3)) {
      near--;
    }
    final head = piece.text.substring(offset(near), offset(at));
    return dash +
        shaper.shape(head, piece.style).width -
        shaped.between(offset(near), offset(at));
  }

  final parts = hyphens == 'auto' ? _syllables(piece) : const <int>{};
  for (var at = first; at < last; at++) {
    final char = chars[at].$3;
    if (levels != null && at > start && level(at) != level(at - 1)) end(at);
    if (piece.joints.contains(offset(at)) && text.starts(at)) end(at);
    if (hyphens != 'none' && char == 0xad && at + 1 < last) {
      end(at + 1, ends: true, dash: dashAt(at + 1));
      continue;
    }
    if (parts.contains(offset(at))) {
      end(at, ends: true, dash: dashAt(at), guessed: true);
    }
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
          level: level(at),
          back: back(at),
        ),
      );
      start = at + 1;
      continue;
    }
    if (text.opens(at + 1)) end(at + 1, ends: true);
  }
  end(last);
  final (kern, lead) = _kern(pieces, index, shaper);
  if (kern != 0 && units.lastOrNull?.piece == index) {
    units.add(units.removeLast().kerned(kern));
  }
  return lead;
}

(double, double) _kern(List<Piece> pieces, int index, TextShaper shaper) {
  final Piece(:text, :style) = pieces[index];
  final next = _joined(pieces, index);
  if (next == null || text.isEmpty) return (0, 0);
  if (!same(style.letters, next.style.letters)) return (0, 0);
  final (last, first) = (text.characters.last, next.text.characters.first);
  final spaced = isBlank(first.codeUnitAt(0));
  if (spaced && isBlank(last.codeUnitAt(0))) return (0, 0);
  final both = shaper.shape('$last$first', style);
  final head = both.between(0, last.length);
  final kern = head - shaper.shape(last, style).width;
  final lead = isCursive(last.runes.first)
      ? 0.0
      : both.width - head - shaper.shape(first, style).width;
  double real(double kern) => kern.abs() < 1e-3 ? 0 : kern;
  return spaced ? (real(kern), real(lead)) : (real(kern + lead), 0);
}

Piece? _joined(List<Piece> pieces, int index) {
  for (final piece in pieces.skip(index + 1)) {
    if (piece.absent) continue;
    if (piece.atomic) return null;
    if (piece.kind == .text) return piece.text.isEmpty ? null : piece;
    if (!piece.edge) continue;
    final side = piece.kind == .open ? 'left' : 'right';
    final style = piece.host.style;
    for (final name in [
      'margin-$side',
      'padding-$side',
      'border-$side-width',
    ]) {
      final value = style.layout[name] ?? 0;
      if (value != 0 && value != 'auto') return null;
    }
  }
  return null;
}

bool _soft(String text, String hyphens) =>
    hyphens == 'auto' || text.contains('\u00ad');

final _words = RegExp(r"\p{L}+", unicode: true);

String? _language(Piece piece) {
  Box? up = piece.host;
  while (up != null && up.word('lang') == null) {
    up = up.parent;
  }
  return up?.word('lang');
}

Set<int> _syllables(Piece piece) {
  final language = _language(piece);
  if (language == null) return const {};
  return {
    for (final word in _words.allMatches(piece.text))
      for (final at in Hyphens.system.of(word[0]!, language)) word.start + at,
  };
}

final class _Text(final List<Piece> pieces, final List<(int, int, int)> chars) {
  late final _codes = [for (final (_, _, code) in chars) code];
  late final _words = wordsIn(_codes);
  late final _inside = insideLetters(_codes);

  bool starts(int at) => !_inside.contains(at);

  bool opens(int at) {
    if (at <= 0 || at >= chars.length || !starts(at)) return false;
    final (piece, _, before) = chars[at - 1];
    final (other, _, _) = chars[at];
    if (pieces[piece].style.nowrap &&
        (isBlank(before) || !_frees(pieces[piece], pieces[other]))) {
      return false;
    }
    final after = chars[at].$3;
    final by = _by[piece] ??= _byOf(piece);
    if (_plain(before) && _plain(after) && !by.all && !by.any) return false;
    if (before == 0x20 && _plain(after)) return true;
    if (_plain(before) && after == 0x20) return false;
    return breaksAt(_codes, at, words: _words, by: by);
  }

  static bool _plain(int code) =>
      code >= 0x30 && code <= 0x39 ||
      code >= 0x61 && code <= 0x7a ||
      code >= 0x41 && code <= 0x5a;

  static bool _frees(Piece piece, Piece next) {
    final around = {
      for (var up = _holder(next); up != null; up = up.parent) up,
    };
    var up = _holder(piece);
    while (up != null && !around.contains(up)) {
      up = up.parent;
      if (up != null && !up.style.nowrap) return true;
    }
    return false;
  }

  static Box? _holder(Piece piece) =>
      piece.atomic ? piece.host.parent : piece.host;

  final _by = <int, Breaks>{};

  Breaks _byOf(int piece) {
    final style = pieces[piece].style;
    final parts = style.str('word-break');
    return (
      all: parts == 'break-all',
      any: style.str('line-break') == 'anywhere',
      keep: parts == 'keep-all',
      strict: style.str('line-break') == 'strict',
      chinese: _zh.hasMatch(_language(pieces[piece]) ?? ''),
    );
  }

  static final _zh = RegExp(r'^zh\b', caseSensitive: false);
}

final class _Clones(List<Piece> pieces, Sizes sizes) {
  this {
    final open = <(double, double)>[];
    final starts = <int>[];
    final ends = <int, int>{};
    for (final (index, piece) in pieces.indexed) {
      if (piece.kind == .open) starts.add(index);
      if (piece.kind == .close) ends[starts.removeLast()] = index;
    }
    double sum(double Function((double, double)) side) =>
        open.fold(0, (all, held) => all + side(held));
    for (final (index, piece) in pieces.indexed) {
      _before.add((sum((held) => held.$1), sum((held) => held.$2)));
      if (piece.host.clones) {
        if (piece.kind == .open) {
          final end = ends[index];
          open.add((sizes(index), end == null ? 0 : sizes(end)));
        }
        if (piece.kind == .close) open.removeLast();
      }
    }
  }

  final _before = <(double, double)>[];

  double leads(int piece) => _before[piece].$1;

  double closes(int piece) => _before[piece].$2;
}

final class LineBreaker(
  final List<Piece> pieces,
  final TextShaper shaper,
  final Sizes sizes,
  final List<Unit> _source,
  final CssStyle base, {
  final (double, double) Function(int piece)? laps,
}) {
  final _made = <Unit>[];
  int _next = 0;
  Unit? _rest;
  (int, int, int, Unit?)? _cut;

  int get _count => _made.length + _source.length - _next;

  Unit unit(int at) {
    final ahead = at - _made.length;
    if (ahead < 0) return _made[at];
    return (ahead == 0 ? _rest : null) ?? _source[_next + ahead];
  }

  void uncut(int start) {
    if (_cut case (final at, final made, final next, final rest)
        when at >= start) {
      final kept = math.max(start, made);
      _made.length = kept;
      _next = next + kept - made;
      _rest = kept == made ? rest : null;
      _cut = null;
    }
  }

  late final _clones =
      pieces.any((piece) => piece.kind == .open && piece.host.clones)
      ? _Clones(pieces, sizes)
      : null;
  int _tight = -1;

  late final _rubied = pieces.any((piece) => isRuby(piece.host));

  Lapping? _lapping() => switch (laps) {
    final laps? when _rubied => Lapping(pieces, laps),
    _ => null,
  };

  double _led(int start) => start == 0 || start >= _count
      ? 0
      : _clones?.leads(unit(start).piece) ?? 0;

  double wide(Unit unit, double x) {
    if (unit.tab) return tabAt(shaper, pieces[unit.piece].style, x);
    return switch (pieces[unit.piece].kind) {
      .text => unit.width,
      _ => sizes(unit.piece),
    };
  }

  bool _tears(Unit unit, {required bool least}) {
    final piece = pieces[unit.piece];
    if (!piece.fills || piece.atomic || unit.tab || unit.forced) return false;
    if (piece.style.nowrap || piece.style.combined) return false;
    return piece.style.str('overflow-wrap') == 'anywhere' ||
        piece.style.str('word-break') == 'break-word' ||
        !least && piece.style.str('overflow-wrap') == 'break-word';
  }

  int _torn(Unit unit, double room, {required bool some}) {
    final piece = pieces[unit.piece];
    final shaped = shaper.shape(piece.text, piece.style);
    var at = unit.from;
    final range = CharacterRange.at(piece.text, unit.from);
    while (at < unit.to && range.moveNext()) {
      final end = range.stringBeforeLength + range.current.length;
      final next = math.min(end, unit.to);
      final fits = shaped.between(unit.from, next) <= room + _slack;
      if (!fits && (at > unit.from || !some)) break;
      at = next;
    }
    return some && at == unit.from ? unit.to : at;
  }

  void _tear(int index, int at) {
    _cut = (index, _made.length, _next, _rest);
    while (_made.length < index) {
      _made.add(unit(_made.length));
      _next++;
      _rest = null;
    }
    final whole = unit(index);
    final piece = pieces[whole.piece];
    final shaped = shaper.shape(piece.text, piece.style);
    final head = shaped.between(whole.from, at);
    _made.add(
      whole._but(
        to: at,
        width: head,
        space: 0,
        ends: true,
        kern: 0,
        dash: 0,
        torn: true,
      ),
    );
    _rest = whole._but(from: at, width: whole.width - head);
  }

  (Line, Unit) opening(double room, double indent) {
    final end = _lineEnd(0, room, least: false, before: indent);
    return (line(0, end, indent), unit(end - 1));
  }

  List<Line> lines(
    double room, {
    double indent = 0,
    int from = 0,
    double Function(int line)? rooms,
  }) {
    final made = <Line>[];
    var start = from;
    while (start < _count) {
      final before = start == 0 ? indent : 0.0;
      final own = rooms?.call(made.length) ?? room;
      final end = _lineEnd(start, own, least: false, before: before);
      made.add(line(start, end, before));
      start = end;
    }
    return made;
  }

  double least({double indent = 0}) {
    var most = 0.0;
    for (var start = 0; start < _count;) {
      final before = start == 0 ? indent : 0.0;
      final end = _lineEnd(start, 0, least: true, before: before);
      final width =
          _alone(start, end, before) ??
          line(start, end, before, least: true).width;
      most = math.max(most, width);
      start = end;
    }
    return most;
  }

  double? _alone(int start, int end, double before) {
    final unit = this.unit(start);
    final Piece(:kind, :style) = pieces[unit.piece];
    if (end - start != 1 || kind != .text || _clones != null || _rubied) {
      return null;
    }
    if (unit.tab || unit.forced || unit.dash > 0) return null;
    return before +
        shaper.raised(unit.width + math.min(0.0, unit.space), style);
  }

  int past(Unit unit, int piece) {
    for (var at = 0; at < _count; at++) {
      final held = this.unit(at);
      if (held.piece != piece || held.to < unit.to) continue;
      if (held.to > unit.to) _tear(at, unit.to);
      return at + 1;
    }
    return _count;
  }

  Iterable<Unit> after(int at) =>
      Iterable.generate(_count - at, (ahead) => unit(at + ahead));

  bool ends(int at) => at >= _count;

  (int, Line) next(int start, double room, double before, Floating floated) {
    final end = _lineEnd(
      start,
      room,
      least: false,
      before: before,
      floated: floated,
    );
    return (end, line(start, end, before));
  }

  int _lineEnd(
    int start,
    double room, {
    required bool least,
    required double before,
    Floating? floated,
  }) {
    _tight = -1;
    var wide = room;
    final opening = least || start >= _count ? 0.0 : _opening(unit(start));
    var x = before + opening + _led(start);
    final lapping = _lapping();
    var filled = false;
    int? fit;
    var whole = false;
    for (var at = start; at < _count; at++) {
      final unit = this.unit(at);
      final kind = pieces[unit.piece].kind;
      if (kind == .float) {
        if (fit == at) fit = at + 1;
        if (floated != null) wide = floated(unit.piece, at, x, filled: filled);
        continue;
      }
      if (kind == .close && fit == at) {
        fit = at + 1;
        x += this.wide(unit, x);
        continue;
      }
      if (lapping != null) x -= lapping.back(unit);
      final long = this.wide(unit, x);
      if (x + long > wide + _slack && !unit.forced) {
        if (!least && x + long - _pinched(unit) <= wide + _slack) {
          _tight = at;
          return _closed(at + 1);
        }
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
      if (!unit.ends || unit.closing && whole) continue;
      whole = whole || !unit.guessed;
      if (unit.dash == 0 || fit == null || x + unit.dash <= wide + _slack) {
        fit = at + 1;
      }
    }
    return _count;
  }

  int _closed(int at) {
    var end = at;
    while (end < _count && pieces[unit(end).piece].kind == .close) {
      end++;
    }
    return end;
  }

  Line line(int start, int end, double before, {bool least = false}) {
    final units = [for (var at = start; at < end; at++) unit(at)];
    final opened = units.isNotEmpty && !least;
    if (opened) {
      final wider = _opening(units.first);
      units.first = units.first._but(width: units.first.width + wider);
    }
    if (_tight >= start && _tight < end) {
      final unit = units[_tight - start];
      units[_tight - start] = unit._but(
        width: unit.width - _pinched(unit),
        sign: pinch,
      );
    }
    if (_lapping() case final lapping?) {
      var last = 0;
      for (var at = 0; at < units.length; at++) {
        final fills = pieces[units[at].piece].fills;
        final back = lapping.back(units[at]);
        final text = pieces[units[at].piece].kind == .text;
        final to = text ? last + 1 : at;
        if (back > 0) units[to] = units[to]._but(lapped: back);
        if (fills) last = at;
      }
    }
    final back = units.any((unit) => unit.back);
    var alone = true;
    for (var at = units.length - 1; at >= 0; at--) {
      final unit = units[at];
      final piece = pieces[unit.piece];
      if (!piece.fills || unit.forced) continue;
      if (unit.space > 0) {
        units[at] = piece.style.preserves(0x20) && !back
            ? unit._but(hangs: true)
            : _trimmed(unit, piece, opened: opened && at == 0, least: least);
        if (unit.width == 0) {
          alone = false;
          continue;
        }
      } else if (alone && end < _count && !unit.tab && !least) {
        units[at] = closing(unit, opened: opened && at == 0);
      }
      if (unit.dash > 0 && end < _count) {
        units[at] = unit.withDash(shaper.hyphen(piece.style));
      }
      break;
    }
    final led = before + _led(start);
    var (x, from, own) = (led, led, 0.0);
    int? piece;
    for (final unit in units) {
      if (unit.lapped > 0) (x, piece) = (x - unit.lapped, null);
      if (unit.piece != piece ||
          pieces[unit.piece].joints.contains(unit.from)) {
        (piece, from, own) = (unit.piece, x, 0);
      }
      own += wide(unit, x) + (unit.hangs ? 0 : unit.space);
      final worded = pieces[unit.piece].kind == .text;
      x = from + (worded ? shaper.raised(own, pieces[unit.piece].style) : own);
    }
    if (end < _count) x += _clones?.closes(unit(end).piece) ?? 0;
    return Line(
      units,
      x,
      forced: units.any((unit) => unit.forced) || end == _count,
      back: back,
    );
  }

  double _opening(Unit unit) {
    final Piece(:kind, :text, :style) = pieces[unit.piece];
    if (kind != .text || unit.from == 0 || unit.from >= unit.to) {
      return 0;
    }
    final begun = _begun(text, unit.from, unit.to);
    final own = text.substring(
      unit.from,
      math.min(
        _ahead(text, unit.from, _context),
        math.max(unit.to, _ahead(text, unit.from, _ligature * 2)),
      ),
    );
    final among = unit.begun == begun
        ? unit.begins
        : shaper.shape(text, style).between(unit.from, begun);
    return shaper.shape(own, style).between(0, begun - unit.from) - among;
  }

  double _pinched(Unit unit) {
    final Piece(:kind, :text, :style) = pieces[unit.piece];
    if (kind != .text || !unit.ends || unit.space > 0) return 0;
    if (unit.from >= unit.to || unit.sign.isNotEmpty) return 0;
    final sign = text[unit.to - 1];
    if (!closesWide(sign.codeUnitAt(0))) return 0;
    return shaper.shape(text, style).between(unit.to - 1, unit.to) -
        shaper.shape('$sign$pinch', style).between(0, 1);
  }

  Unit _trimmed(
    Unit unit,
    Piece piece, {
    required bool opened,
    required bool least,
  }) {
    final solid = unit._but(
      to: unit.to - _blanks(piece.text, unit),
      space: 0,
      kern: 0,
    );
    if (least || base.raggedEnd && !_marked(piece.host)) return solid;
    return closing(solid, opened: opened);
  }

  static bool _marked(Box host) {
    if (host.style.filled || host.style.list('box-shadow').isNotEmpty) {
      return true;
    }
    for (final side in ['top', 'right', 'bottom', 'left']) {
      if ((host.style.layout['border-$side-width'] ?? 0) != 0) return true;
    }
    for (Box? up = host; up != null && !up.style.loose; up = up.parent) {
      if (up.style.str('text-decoration-line', 'none') != 'none') return true;
    }
    return false;
  }

  Unit closing(Unit unit, {bool opened = false}) {
    final Piece(:text, :style, :kind) = pieces[unit.piece];
    if (kind != .text || unit.to < 1) return unit;
    if (unit.to >= text.length) {
      return unit._but(width: unit.width - unit.kern, kern: 0);
    }
    final last = unit.to - 1;
    if (unit.width == 0 || isBlank(text.codeUnitAt(last))) return unit;
    final own = text.substring(unit.from, unit.to);
    final leads = opened && unit.from > 0 || opensWide(own.codeUnitAt(0));
    final first = own.characters.take(opened ? _ligature : 1).string.length;
    if (opened && first == own.length) {
      return unit._but(width: shaper.shape(own, style).between(0, first));
    }
    final from = leads && (opened || own.length > 1) ? first : 0;
    final alone = shaper.shape(own, style).between(from, own.length);
    final among = shaper.shape(text, style).between(unit.from + from, unit.to);
    return unit._but(width: unit.width + alone - among);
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
