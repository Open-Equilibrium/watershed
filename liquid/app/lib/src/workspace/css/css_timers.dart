import 'dart:async';
import 'dart:math' as math;

import 'css_value.dart';

final class CssTimers {
  CssTimers(this.fire);

  final void Function(int id) fire;
  final _held = <int, _Timer>{};
  final _ended = <int>{};
  var _paused = false;

  void want(List<Object?> timers) {
    final wanted = {
      for (final timer in timers.cast<List<Object?>>()) timer[0]! as int: timer,
    };
    _ended.retainAll(wanted.keys);
    _held.removeWhere((id, timer) {
      final gone = !wanted.containsKey(id);
      if (gone) timer.clock?.cancel();
      return gone;
    });
    for (final MapEntry(key: id, value: timer) in wanted.entries) {
      if (_ended.contains(id) || _held.containsKey(id)) continue;
      _start(
        id,
        _held[id] = _Timer(number(timer[1]).round(), once: timer.length > 2),
      );
    }
  }

  set paused(bool paused) {
    if (paused == _paused) return;
    _paused = paused;
    for (final MapEntry(key: id, value: timer) in _held.entries) {
      timer.clock?.cancel();
      _start(id, timer);
    }
  }

  void _start(int id, _Timer timer) {
    if (_paused) return;
    final left = timer.due.difference(DateTime.now()).inMilliseconds;
    timer.clock = Timer(Duration(milliseconds: math.max(0, left)), () {
      timer.due = DateTime.now().add(Duration(milliseconds: timer.ms));
      if (timer.once) {
        _held.remove(id);
        _ended.add(id);
      } else {
        _start(id, timer);
      }
      fire(id);
    });
  }

  void clear() {
    for (final timer in _held.values) {
      timer.clock?.cancel();
    }
    _held.clear();
    _ended.clear();
  }
}

final class _Timer {
  _Timer(this.ms, {required this.once});

  final int ms;
  final bool once;
  late DateTime due = DateTime.now().add(Duration(milliseconds: ms));
  Timer? clock;
}
