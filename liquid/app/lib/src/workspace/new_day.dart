import 'dart:async';

import 'package:flutter/foundation.dart' show VoidCallback;

import '../format.dart' show calendarDay;

class NewDay(final VoidCallback _begins) {
  Timer? _midnight;
  Timer? _look;
  int _day = 0;
  int _readers = 0;

  void follow() {
    if (_readers++ > 0) return;
    _day = calendarDay(.now());
    _wait();
    final elapsed = Stopwatch()..start();
    var last = DateTime.now();
    _look = Timer.periodic(const Duration(minutes: 1), (_) {
      final now = DateTime.now();
      final drift = now.difference(last) - elapsed.elapsed;
      elapsed.reset();
      if (calendarDay(now) != _day ||
          now.timeZoneOffset != last.timeZoneOffset ||
          now.timeZoneName != last.timeZoneName ||
          drift.abs().inSeconds > 1) {
        _begin();
      }
      last = now;
    });
  }

  void leave() {
    if (--_readers == 0) _stop();
  }

  void _wait() {
    final now = DateTime.now();
    final next = DateTime(now.year, now.month, now.day + 1);
    _midnight = Timer(
      next.difference(now) + const Duration(seconds: 1),
      _begin,
    );
  }

  void _begin() {
    _midnight?.cancel();
    _day = calendarDay(.now());
    _wait();
    _begins();
  }

  void _stop() {
    _midnight?.cancel();
    _look?.cancel();
  }
}
