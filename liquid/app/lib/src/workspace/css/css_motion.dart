import 'dart:math' as math;

import 'css_lerp.dart';
import 'css_style.dart';
import 'css_turns.dart';
import 'css_value.dart';

double eased(Object? curve, double t) {
  switch (curve) {
    case ['cb', num x1, num y1, num x2, num y2]:
      if (x1 == y1 && x2 == y2) return t;
      if (t <= 0 || t >= 1) return t.clamp(0, 1);
      double along(num a, num b, double s) =>
          3 * a * s * (1 - s) * (1 - s) + 3 * b * s * s * (1 - s) + s * s * s;
      var (low, high) = (0.0, 1.0);
      for (var turn = 0; turn < 32; turn++) {
        final middle = (low + high) / 2;
        along(x1, x2, middle) < t ? low = middle : high = middle;
      }
      return along(y1, y2, low);
    case ['steps', num count, final edge]:
      final step = (t * count).floor() + (edge == 'start' ? 1 : 0);
      return (step / count).clamp(0, 1);
    case ['linear', final List<Object?> points]:
      return _piecewise(points, t);
    default:
      return t;
  }
}

double _piecewise(List<Object?> points, double t) {
  double out(int i) => number((points[i]! as List)[0]);
  double at(int i) =>
      number((points[i]! as List)[1], i / math.max(1, points.length - 1));
  for (var i = 1; i < points.length; i++) {
    if (t <= at(i)) {
      final span = at(i) - at(i - 1);
      final share = span <= 0 ? 1.0 : (t - at(i - 1)) / span;
      return out(i - 1) + (out(i) - out(i - 1)) * share;
    }
  }
  return points.isEmpty ? t : out(points.length - 1);
}

const _starts = <String, Object?>{
  'opacity': 1,
  'transform': <Object?>[],
  'translate': <Object?>[],
  'rotate': <Object?>[],
  'scale': <Object?>[],
  'filter': <Object?>[],
  'backdrop-filter': <Object?>[],
  'box-shadow': <Object?>[],
  'text-shadow': <Object?>[],
  'background-color': '#00000000',
  'letter-spacing': 0,
  'stroke-dashoffset': 0,
  'outline-offset': 0,
  'fill-opacity': 1,
  'stroke-opacity': 1,
};

const _turns = {'transform', 'translate', 'rotate', 'scale'};

Object? _mixed(String name, Object? a, Object? b, double t) =>
    _turns.contains(name) && a is List<Object?> && b is List<Object?>
    ? lerpTurns(a, b, t)
    : lerpNamed(name, a, b, t);

Object? _startOf(CssStyle style, String name) {
  if (_starts.containsKey(name)) return _starts[name];
  if (name.startsWith('border-') && name.endsWith('-color')) {
    return hexOf(style.colour);
  }
  final zero =
      name.startsWith('margin') ||
      name.startsWith('padding') ||
      name.endsWith('-width') && name.startsWith('border');
  if (zero || name.endsWith('gap')) return 0;
  if (name.endsWith('-radius')) return const [0, 0];
  return null;
}

final class _Transition {
  _Transition(
    this.name,
    this.from,
    this.to,
    this.start,
    this.length,
    this.curve,
  );

  final String name;
  final Object? from;
  final Object? to;
  final double start;
  final double length;
  final Object? curve;

  bool over(double now) => now >= start + length;

  Object? at(double now) => now <= start
      ? from
      : _mixed(name, from, to, eased(curve, (now - start) / length));
}

typedef Milestone = ({String on, String name, double time});

final class Motion {
  final _transitions = <String, _Transition>{};
  final _started = <String, double>{};
  final _turns = <String, int>{};
  final happened = <Milestone>[];
  CssStyle? _shown;

  bool _running = false;
  double? _last;

  bool get running => _running;

  Set<String> touched = const {};

  void retarget(CssStyle old, CssStyle next, double now) {
    if (identical(old, next)) return;
    final names = next.list('transition-property');
    if (names.isEmpty) {
      _transitions.clear();
      return;
    }
    final shown = _shown ?? old;
    for (final name in {...old.map.keys, ...next.map.keys}) {
      final to = next.map[name] ?? _startOf(next, name);
      final running = _transitions[name];
      if (same(running?.to ?? old.map[name] ?? _startOf(old, name), to)) {
        continue;
      }
      _transitions.remove(name);
      final index = names.lastIndexWhere(
        (entry) => entry == 'all' || entry is List && entry.contains(name),
      );
      if (index < 0) continue;
      final length = number(next.cycled('transition-duration', index));
      final delay = number(next.cycled('transition-delay', index));
      final from = shown.map[name] ?? _startOf(shown, name);
      if (length + delay <= 0 || from == null || to == null) continue;
      if (!glides(name, from, to)) continue;
      _transitions[name] = _Transition(
        name,
        from,
        to,
        now + delay,
        math.max(length, 1e-6),
        next.cycled('transition-timing-function', index),
      );
    }
  }

  CssStyle sample(CssStyle base, double now, {bool still = false}) {
    final over = <String, Object?>{};
    _running = false;
    _transitions.removeWhere((name, move) {
      final over = still || move.over(now);
      if (over) {
        happened.add((on: 'onTransitionEnd', name: name, time: move.length));
      }
      return over;
    });
    for (final MapEntry(:key, :value) in _transitions.entries) {
      over[key] = value.at(now);
      _running = true;
    }
    final names = base.list('animation-name');
    _started.removeWhere((name, _) => !names.contains(name));
    _turns.removeWhere((name, _) => !names.contains(name));
    for (var index = 0; index < names.length; index++) {
      final name = '${names[index]}';
      if (name == 'none') continue;
      if (base.cycled('animation-play-state', index) == 'paused') {
        _started[name] = (_started[name] ?? now) + now - (_last ?? now);
      }
      if (still &&
          number(base.cycled('animation-iteration-count', index)) < 0) {
        continue;
      }
      final passed = now - (_started[name] ??= now);
      _animate(base, index, still ? double.maxFinite : passed, over);
    }
    _last = now;
    touched = over.keys.toSet();
    return _shown = over.isEmpty ? base : CssStyle({...base.map, ...over});
  }

  void _passed(String name, double length, double turns, double count) {
    void tell(String on, num time) =>
        happened.add((on: on, name: name, time: time.toDouble()));
    final before = _turns[name];
    if (before == null) tell('onAnimationStart', 0);
    if (before == -1) return;
    if (count >= 0 && turns >= count) {
      _turns[name] = -1;
      return tell('onAnimationEnd', length * count);
    }
    final turn = turns.floor();
    if (turn > (before ?? 0)) tell('onAnimationIteration', length * turn);
    _turns[name] = turn;
  }

  void _animate(CssStyle base, int index, double passed, Json over) {
    final frames = base.list('animation-frames')[index]! as List<Object?>;
    final length = number(base.cycled('animation-duration', index));
    final count = number(base.cycled('animation-iteration-count', index), 1);
    final fill = base.cycled('animation-fill-mode', index);
    final direction = '${base.cycled('animation-direction', index)}';
    final paused = base.cycled('animation-play-state', index) == 'paused';
    final delay = number(base.cycled('animation-delay', index));
    final time = passed - delay;
    if (frames.isEmpty) return;
    if (time < 0) {
      if (!paused) _running = true;
      if (fill != 'backwards' && fill != 'both') return;
    }
    final turns = length <= 0 ? count : math.max(0, time) / length;
    final ended = count >= 0 && turns >= count;
    _passed('${base.list('animation-name')[index]}', length, turns, count);
    if (ended && fill != 'forwards' && fill != 'both') return;
    if (!ended && !paused) _running = true;
    final place = ended ? count : turns;
    var turn = place.floor();
    var share = place - turn;
    if (ended && share == 0 && place > 0) {
      turn -= 1;
      share = 1;
    }
    final back = switch (direction) {
      'reverse' => true,
      'alternate' => turn.isOdd,
      'alternate-reverse' => turn.isEven,
      _ => false,
    };
    _frame(
      base,
      frames,
      back ? 1 - share.toDouble() : share.toDouble(),
      base.cycled('animation-timing-function', index),
      over,
    );
  }

  void _frame(
    CssStyle base,
    List<Object?> frames,
    double at,
    Object? curve,
    Json over,
  ) {
    final names = {
      for (final frame in frames) ...((frame! as List)[1] as Json).keys,
    };
    for (final name in names) {
      var (from, to) = (0.0, 1.0);
      Object? before = base.map[name] ?? _startOf(base, name);
      Object? after = before;
      Object? own;
      for (final raw in frames) {
        final [offset, values, ease] = raw! as List<Object?>;
        final values_ = values! as Json;
        if (!values_.containsKey(name)) continue;
        final place = number(offset);
        if (place <= at) {
          (from, before, own) = (place, values_[name], ease);
        } else {
          (to, after) = (place, values_[name]);
          break;
        }
      }
      if (at >= 1 && from == 1) {
        over[name] = before;
        continue;
      }
      final span = to - from;
      final share = span <= 0 ? 1.0 : (at - from) / span;
      over[name] = _mixed(name, before, after, eased(own ?? curve, share));
    }
  }
}
