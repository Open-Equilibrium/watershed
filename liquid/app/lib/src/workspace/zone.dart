import 'dart:async';

import 'package:flutter/foundation.dart' show VoidCallback;

import '../format.dart' show calendarDay;
import '../rust/api/chart.dart';
import '../rust/api/replica.dart';

const _firstYear = 2000;
const _week = 7 * 24 * 60 * 60;
const _ahead = 57;

DateTime _at(int seconds) => .fromMillisecondsSinceEpoch(seconds * 1000);

int _seconds(DateTime at) => at.millisecondsSinceEpoch ~/ 1000;

int localOffset(int seconds) => _at(seconds).timeZoneOffset.inSeconds;

List<BridgeZoneOffset> zoneOffsets(
  DateTime now, [
  int Function(int seconds) offset = localOffset,
]) {
  final last = _seconds(now) + _ahead * _week;
  var from = _seconds(.utc(_firstYear));
  final found = [BridgeZoneOffset(from: from, seconds: offset(from))];
  while (from < last) {
    final until = from + _week;
    final after = offset(until);
    if (after != found.last.seconds) {
      var (before, changed) = (from, until);
      while (changed - before > 1) {
        final middle = (before + changed) ~/ 2;
        if (offset(middle) == found.last.seconds) {
          before = middle;
        } else {
          changed = middle;
        }
      }
      found.add(BridgeZoneOffset(from: changed, seconds: after));
    }
    from = until;
  }
  return found;
}

class NewDay(final VoidCallback _begins) {
  Timer? _midnight;
  Timer? _look;
  int _day = 0;

  void watch(bool wanted) {
    if (!wanted) return dispose();
    if (_midnight != null) return;
    _day = calendarDay(.now());
    _wait();
    _look = Timer.periodic(const Duration(minutes: 1), (_) {
      if (calendarDay(.now()) != _day) _begin();
    });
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

  void dispose() {
    _midnight?.cancel();
    _look?.cancel();
    _midnight = _look = null;
  }
}

class HeldZone(final LiquidWorkspace _workspace) {
  Object? _known;
  Future<void>? _holding;

  Future<void>? hold() {
    final now = DateTime.now();
    final known = (
      now.year * 12 + now.month,
      now.timeZoneName,
      now.timeZoneOffset,
      DateTime(now.year).timeZoneOffset,
      DateTime(now.year, 7).timeZoneOffset,
    );
    if (known == _known) return _holding;
    _known = known;
    late final Future<void> holding;
    return _holding = holding = _workspace
        .setZone(offsets: zoneOffsets(now))
        .onError((Object error, StackTrace trace) {
          _known = null;
          Error.throwWithStackTrace(error, trace);
        })
        .whenComplete(() {
          if (identical(_holding, holding)) _holding = null;
        });
  }
}
