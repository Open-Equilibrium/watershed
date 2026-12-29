import 'dart:math' as math;

import 'css_lerp.dart';
import 'css_style.dart';
import 'css_timeline.dart';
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
      final step =
          (t * count).floor() + (edge == 'start' || edge == 'both' ? 1 : 0);
      final jumps = switch (edge) {
        'none' => count - 1,
        'both' => count + 1,
        _ => count,
      };
      return (step / jumps).clamp(0, 1);
    case ['linear', final List<Object?> points]:
      return _piecewise(points, t);
    default:
      return t;
  }
}

double _piecewise(List<Object?> points, double t) {
  double out(int i) => number((points[i]! as List)[0]);
  double at(int i) => number((points[i]! as List)[1]);
  if (points.length < 2) return points.isEmpty ? t : out(0);
  final next = points.indexWhere(
    (point) => t <= number((point! as List)[1]),
    1,
  );
  final i = next < 0 ? points.length - 1 : next;
  final span = at(i) - at(i - 1);
  if (span <= 0) return out(i);
  return out(i - 1) + (out(i) - out(i - 1)) * (t - at(i - 1)) / span;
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
  'visibility': 'visible',
};

const _turns = {'transform', 'translate', 'rotate', 'scale'};

Object? _mixed(String name, Object? a, Object? b, double t) =>
    _turns.contains(name) && a is List<Object?> && b is List<Object?>
    ? lerpTurns(a, b, t)
    : lerpNamed(name, a, b, t);

String _seen(bool visible) => visible ? 'visible' : 'hidden';

Object? _startOf(CssStyle style, String name) {
  if (_starts.containsKey(name)) return _starts[name];
  if (name.startsWith('border-') && name.endsWith('-color')) {
    return hexOf(style.colour);
  }
  if (name.startsWith('border-') && name.endsWith('-width')) {
    return 3 * style.zoom;
  }
  final zero = name.startsWith('margin') || name.startsWith('padding');
  if (zero || name.endsWith('gap')) return 0;
  if (name.endsWith('-radius')) return const [0, 0];
  return null;
}

final class _Transition(
  final String name,
  final Object? from,
  final Object? to,
  final double start,
  final double length,
  final Object? curve, {
  required final Object? origin,
  required final double share,
}) {
  bool over(double now) => now >= start + length;

  Object? at(double now) => now < start
      ? from
      : _mixed(name, from, to, eased(curve, (now - start) / length));

  double back(double now) {
    final done = now < start ? 0.0 : eased(curve, (now - start) / length);
    return (done * share + 1 - share).abs().clamp(0, 1);
  }
}

final class Glide(
  final List<double> times,
  final List<CssStyle> steps,
  final List<(String, double)> ends,
) {
  double start = 0;

  Set<String> changes(CssStyle base) => {
    for (final step in steps)
      if (!identical(step, base))
        for (final name in {...step.map.keys, ...base.map.keys})
          if (!same(step.map[name], base.map[name])) name,
  };
}

typedef Milestone = ({String on, String name, double time});

final class Motion() {
  final _transitions = <String, _Transition>{};
  final _started = <String, double>{};
  final _shares = <String, double?>{};
  final _turns = <String, int>{};
  final happened = <Milestone>[];
  CssStyle? _shown;
  bool? _given;

  Glide? _glide;
  Set<String> _gliding = const {};

  bool _running = false;
  double? _last;

  bool get running => _running;

  Set<String> touched = const {};

  void glide(Glide? glide, CssStyle base, double now) {
    _glide = glide?..start = now;
    _gliding = glide?.changes(base) ?? const {};
  }

  void _glided(Glide glide, CssStyle base, double now, Json over, bool still) {
    final Glide(:times, :steps) = glide;
    final passed = math.max(0.0, now - glide.start);
    if (still || passed >= times.last) {
      _glide = null;
      for (final (name, time) in glide.ends) {
        happened.add((on: 'onTransitionEnd', name: name, time: time));
      }
      return;
    }
    _running = true;
    final at = times.lastIndexWhere((time) => time <= passed + 1e-5);
    final from = steps[at];
    final to = at + 1 < steps.length ? steps[at + 1] : base;
    final share = math.max(
      0.0,
      (passed - times[at]) / (times[at + 1] - times[at]),
    );
    for (final name in _gliding) {
      final (a, b) = (from.map[name], to.map[name]);
      over[name] = a != null && b != null && glides(name, a, b)
          ? _mixed(name, a, b, share)
          : a;
    }
  }

  void retarget(CssStyle old, CssStyle next, double now) {
    if (identical(old, next)) return;
    final names = next.list('transition-property');
    int listed(String name) => names.lastIndexWhere(
      (entry) => entry == 'all' || entry is List && entry.contains(name),
    );
    _transitions.removeWhere((name, _) => listed(name) < 0);
    if (names.isEmpty) return;
    final shown = _shown ?? old;
    for (final name in {...old.map.keys, ...next.map.keys}) {
      final to = next.map[name] ?? _startOf(next, name);
      final running = _transitions[name];
      if (same(running?.to ?? old.map[name] ?? _startOf(old, name), to)) {
        continue;
      }
      _transitions.remove(name);
      final index = listed(name);
      if (index < 0) continue;
      final from = running == null
          ? shown.map[name] ?? _startOf(shown, name)
          : running.at(now);
      if (running != null && same(from, to)) continue;
      final turned = running != null && same(running.origin, to);
      final share = turned ? running.back(now) : 1.0;
      final wait = number(next.cycled('transition-delay', index));
      final length = share * number(next.cycled('transition-duration', index));
      final delay = wait < 0 ? share * wait : wait;
      if (length + delay <= 0 || from == null || to == null) continue;
      if (!glides(name, from, to)) continue;
      _transitions[name] = _Transition(
        name,
        from,
        to,
        now + delay,
        math.max(length, 1e-6),
        next.cycled('transition-timing-function', index),
        origin: turned ? running.to : from,
        share: share,
      );
    }
  }

  CssStyle sample(
    CssStyle base,
    double now, {
    bool still = false,
    Along? along,
    bool? given,
  }) {
    _given = given;
    final over = <String, Object?>{};
    _running = false;
    if (_glide case final glide?) _glided(glide, base, now, over, still);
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
    _shares.removeWhere((name, _) => !names.contains(name));
    _turns.removeWhere((name, _) => !names.contains(name));
    for (var index = 0; index < names.length; index++) {
      final name = '${names[index]}';
      if (name == 'none') continue;
      switch (base.cycled('animation-timeline', index)) {
        case 'none':
          _animate(base, index, 0, over, held: true);
          continue;
        case final List<Object?> timeline:
          if (along != null) {
            _shares[name] = along(
              timeline,
              base.cycled('animation-range-start', index),
              base.cycled('animation-range-end', index),
            );
          }
          final share = _shares[name];
          if (share != null) _scrolled(base, index, share, over);
          continue;
      }
      if (base.cycled('animation-play-state', index) == 'paused') {
        _started[name] = (_started[name] ?? now) + now - (_last ?? now);
      }
      if (still &&
          number(base.cycled('animation-iteration-count', index)) < 0) {
        continue;
      }
      final passed = now - (_started[name] ??= now);
      _animate(base, index, still ? .maxFinite : passed, over);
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

  void _scrolled(CssStyle base, int index, double share, Json over) {
    final length = number(base.cycled('animation-duration', index));
    final count = number(base.cycled('animation-iteration-count', index), 1);
    final delay = number(base.cycled('animation-delay', index));
    final fill = base.cycled('animation-fill-mode', index);
    if (count < 0 ||
        share < 0 && fill != 'backwards' && fill != 'both' ||
        share > 1 && fill != 'forwards' && fill != 'both') {
      return;
    }
    if (length <= 0) {
      return _placed(base, index, share.clamp(0, 1) * count, count, over);
    }
    final time = share.clamp(0, 1) * (delay + length * count) - delay;
    if (time < 0 && fill != 'backwards' && fill != 'both') return;
    _placed(base, index, math.max(0, time) / length, count, over);
  }

  void _animate(
    CssStyle base,
    int index,
    double passed,
    Json over, {
    bool held = false,
  }) {
    final frames = base.list('animation-frames')[index]! as List<Object?>;
    final length = number(base.cycled('animation-duration', index));
    final count = number(base.cycled('animation-iteration-count', index), 1);
    final fill = base.cycled('animation-fill-mode', index);
    final paused =
        held || base.cycled('animation-play-state', index) == 'paused';
    final delay = number(base.cycled('animation-delay', index));
    final time = passed - delay;
    if (frames.isEmpty) return;
    if (time < 0) {
      if (!paused) _running = true;
      if (fill != 'backwards' && fill != 'both') return;
    }
    final turns = length <= 0 ? count : math.max(0, time) / length;
    final ended = count >= 0 && turns >= count;
    if (!held) {
      _passed('${base.list('animation-name')[index]}', length, turns, count);
    }
    if (ended && fill != 'forwards' && fill != 'both') return;
    if (!ended && !paused) _running = true;
    _placed(base, index, ended ? count : turns, count, over);
  }

  void _placed(
    CssStyle base,
    int index,
    double place,
    double count,
    Json over,
  ) {
    final frames = base.list('animation-frames')[index]! as List<Object?>;
    if (frames.isEmpty) return;
    final ended = count >= 0 && place >= count;
    final direction = '${base.cycled('animation-direction', index)}';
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
      final given = name == 'visibility' ? _given : null;
      Object? before = given == null
          ? base.map[name] ?? _startOf(base, name)
          : _seen(given);
      Object? after = before;
      Object? own;
      for (final raw in frames) {
        final [offset, values, ease] = raw! as List<Object?>;
        final values_ = values! as Json;
        if (!values_.containsKey(name)) continue;
        final place = number(offset);
        if (place <= at && place < 1) {
          (from, before, own) = (place, values_[name], ease);
        } else {
          (to, after) = (place, values_[name]);
          break;
        }
      }
      final span = to - from;
      final share = span <= 0 ? 1.0 : (at - from) / span;
      over[name] = _mixed(name, before, after, eased(own ?? curve, share));
    }
  }
}
