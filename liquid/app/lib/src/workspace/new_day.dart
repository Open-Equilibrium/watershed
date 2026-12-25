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
    _look = Timer.periodic(const Duration(minutes: 1), (_) {
      if (calendarDay(.now()) != _day) _begin();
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
