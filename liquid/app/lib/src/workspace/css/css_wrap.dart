import 'dart:math' as math;

import 'css_box.dart';
import 'css_inline.dart';
import 'css_style.dart';

const _overfull = 1e12;
const _orphan = 10000.0;

typedef _Break = ({
  int end,
  double onward,
  double stops,
  double cost,
  bool hyphen,
});
typedef _Score = ({double score, int from, int line});

final class Wrapping {
  Wrapping(this.breaker, this.base, this.room, [this.rooms]);

  final LineBreaker breaker;
  final CssStyle base;
  final double room;
  final double Function(int line)? rooms;

  double _room(int line) => rooms?.call(line) ?? room;

  static const balancedLines = 6;
  static const _prettyLines = 4;

  double get _step => room * base.fontSize / base.zoom;
  bool get _justified => base.str('text-align') == 'justify';
  double get _hyphen => _step * (_justified ? 0.5 : 2);
  double get _line => _justified ? 0 : _hyphen * 2;

  List<Line> pretty(List<Line> usual, {double indent = 0, int from = 0}) {
    final lines = <Line>[];
    var (first, start) = (0, from);
    for (var at = 0; at < usual.length; at++) {
      if (!usual[at].forced && at + 1 < usual.length) continue;
      final part = usual.sublist(first, at + 1);
      final before = first == 0 ? indent : 0.0;
      lines.addAll(_eased(part, start, before, first));
      start = part.fold(start, (sum, line) => sum + line.units.length);
      first = at + 1;
    }
    return lines;
  }

  List<Line> _eased(List<Line> usual, int start, double indent, int first) {
    if (usual.length < 2 || _odd(usual, first)) return usual;
    final held = math.max(0, usual.length - _prettyLines);
    final lines = usual.sublist(held);
    final last = _room(first + usual.length - 1);
    if (!_lonely(lines.last, last) && !_dashed(lines)) return usual;
    final at = usual
        .take(held)
        .fold(start, (sum, line) => sum + line.units.length);
    final better = _best(
      lines,
      at,
      held == 0 ? indent : 0,
      first: first + held,
      balanced: false,
    );
    return better == null ? usual : [...usual.take(held), ...better];
  }

  List<Line>? balanced(List<Line> usual, double indent) {
    final end = usual.indexWhere((line) => line.forced) + 1;
    final part = usual.sublist(0, end == 0 ? usual.length : end);
    if (part.length < 2 || part.length > balancedLines) return usual;
    if (_odd(part, 0)) return null;
    final better = _best(part, 0, indent, balanced: true);
    return better == null ? null : [...better, ...usual.skip(part.length)];
  }

  bool _odd(List<Line> lines, int first) => lines.indexed.any(
    (held) =>
        held.$2.width > _room(first + held.$1) + 0.02 ||
        held.$2.units.any((unit) => unit.tab || unit.torn),
  );

  bool _lonely(Line line, double room) {
    if (line.width >= room / 3) return false;
    final filling = line.units.lastIndexWhere(
      (unit) => breaker.pieces[unit.piece].fills && !unit.forced,
    );
    return !line.units
        .take(math.max(0, filling))
        .any((unit) => unit.ends && !unit.guessed);
  }

  bool _dashed(List<Line> lines) {
    if (lines.length < 3) return false;
    bool dashed(Line line) => line.units.any((unit) => unit.sign.isNotEmpty);
    return dashed(lines[lines.length - 2]) && dashed(lines[lines.length - 3]);
  }

  List<_Break> _breaks(int start, int end) {
    final breaks = <_Break>[
      (end: start, onward: 0, stops: 0, cost: 0, hyphen: false),
    ];
    var (onward, stops) = (0.0, 0.0);
    double whole(double px) => (px * 64 - 1e-3).ceilToDouble() / 64;
    for (var at = start; at < end; at++) {
      final unit = breaker.unit(at);
      final piece = breaker.pieces[unit.piece];
      if (unit.forced) continue;
      if (piece.kind == PieceKind.text) {
        if (unit.width > 0) stops = onward + breaker.closing(unit).width;
        onward += unit.width + unit.space;
      } else {
        onward = whole(onward) + breaker.wide(unit, onward);
        if (piece.fills) stops = onward;
      }
      if (!unit.ends) continue;
      var next = at + 1;
      while (next < end &&
          breaker.pieces[breaker.unit(next).piece].kind == PieceKind.close) {
        onward = whole(onward) + breaker.wide(breaker.unit(next), onward);
        next++;
      }
      at = next - 1;
      if (next >= end) break;
      final hyphen = unit.dash > 0;
      breaks.add((
        end: next,
        onward: onward,
        stops: stops + unit.dash,
        cost: hyphen ? _hyphen : 0,
        hyphen: hyphen,
      ));
    }
    return breaks
      ..add((end: end, onward: onward, stops: stops, cost: 0, hyphen: false));
  }

  List<Line>? _best(
    List<Line> usual,
    int start,
    double indent, {
    required bool balanced,
    int first = 0,
  }) {
    final end = usual.fold(start, (sum, line) => sum + line.units.length);
    final breaks = _breaks(start, end);
    if (breaks.length < 5) return null;
    for (var at = breaks.length - 2; at >= 0; at--) {
      final held = breaks[at];
      breaks[at] = (
        end: held.end,
        onward: held.onward,
        stops: held.stops,
        cost: held.cost + _orphan * base.zoom,
        hyphen: held.hyphen,
      );
      if (!held.hyphen) break;
    }
    final ends = <int>[];
    final scores = _scores(breaks, indent, first, balanced: balanced);
    for (var at = scores.length - 1; at > 0; at = scores[at].from) {
      ends.insert(0, breaks[at].end);
    }
    if (ends.length != usual.length) return null;
    var from = start;
    return [
      for (final (index, to) in ends.indexed)
        breaker.line(from, from = to, index == 0 ? indent : 0),
    ];
  }

  List<_Score> _scores(
    List<_Break> breaks,
    double indent,
    int first, {
    required bool balanced,
  }) {
    final scores = <_Score>[(score: 0, from: 0, line: 0)];
    double fits(int line) =>
        math.max(0, _room(first + line) - (line == 0 ? indent : 0)) + 1 / 64;
    var active = 0;
    for (var end = 1; end < breaks.length; end++) {
      final ending = breaks[end];
      final last = end == breaks.length - 1;
      var (best, from, hope) = (double.infinity, 0, 0.0);
      var line = scores[active].line;
      for (var start = active; start < end; start++) {
        final before = scores[start];
        if (before.line != line) {
          if (fits(before.line) != fits(line)) hope = 0;
          line = before.line;
        }
        if (before.score + hope >= best) continue;
        final spare = breaks[start].onward - ending.stops + fits(line);
        var (loose, more) = (0.0, 0.0);
        if (spare < 0) {
          loose = _overfull;
          active = start + 1;
        } else {
          if (last && !balanced) {
            more = 4 * breaks[start].cost;
          } else {
            loose = spare * spare / base.zoom;
          }
          hope = loose;
        }
        final score = before.score + loose + more;
        if (score <= best) (best, from) = (score, start);
      }
      scores.add((
        score: best + ending.cost + _line,
        from: from,
        line: scores[from].line + 1,
      ));
    }
    return scores;
  }
}
