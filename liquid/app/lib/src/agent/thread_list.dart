import 'dart:math' as math;

import '../rust/api/session.dart';
import '../session/session_state.dart';

/// The sections of the thread list, as T3 Code's sidebar names them.
enum ThreadSection { pinned, working, active, snoozed, settled }

/// The threads of each section, each in T3 Code's order.
class ThreadList {
  const ThreadList({
    required this.pinned,
    required this.working,
    required this.active,
    required this.snoozed,
    required this.settled,
  });

  final List<HostThread> pinned;
  final List<HostThread> working;
  final List<HostThread> active;
  final List<HostThread> snoozed;
  final List<HostThread> settled;

  /// The rows in T3 Code's list order, which ⌘1–⌘9 count.
  List<HostThread> get ordered => [
    ...pinned,
    ...active,
    ...working,
    ...snoozed,
    ...settled,
  ];
}

/// Places each thread in the first section that holds it: snoozed, settled, pinned, working, then
/// active. A snooze holds only until its time, unless a request for the person wakes the thread.
ThreadList partitionThreads(Iterable<HostThread> threads, DateTime now) {
  final nowMs = now.millisecondsSinceEpoch;
  final pinned = <HostThread>[];
  final working = <HostThread>[];
  final active = <HostThread>[];
  final snoozed = <HostThread>[];
  final settled = <HostThread>[];
  for (final listed in threads) {
    final placement = listed.thread.placement;
    final until = placement.snoozedUntilMs;
    if (until != null && until > nowMs && !placement.raisedHand) {
      snoozed.add(listed);
    } else if (placement.settled) {
      settled.add(listed);
    } else if (placement.pinned) {
      pinned.add(listed);
    } else if (placement.working) {
      working.add(listed);
    } else {
      active.add(listed);
    }
  }
  return ThreadList(
    pinned: _pinnedOrder(pinned),
    working: _newestFirst(working, (p) => p.sentMs),
    active: _newestFirst(active, (p) => p.inboxMs),
    snoozed: _ascending(snoozed, (p) => p.snoozedUntilMs),
    settled: _newestFirst(settled, (p) => p.settledMs),
  );
}

/// Keyed pins in key order, then the unkeyed newest first.
List<HostThread> _pinnedOrder(List<HostThread> rows) {
  final keyed =
      rows.where((r) => r.thread.placement.pinOrderKey != null).toList()
        ..sort((a, b) {
          final byKey = a.thread.placement.pinOrderKey!.compareTo(
            b.thread.placement.pinOrderKey!,
          );
          return byKey != 0 ? byKey : a.thread.id.compareTo(b.thread.id);
        });
  final unkeyed = _newestFirst(
    rows.where((r) => r.thread.placement.pinOrderKey == null).toList(),
    (p) => p.createdMs,
  );
  return [...keyed, ...unkeyed];
}

List<HostThread> _newestFirst(
  List<HostThread> rows,
  int? Function(BridgeThreadPlacement) of,
) => _sorted(rows, of, descending: true);

List<HostThread> _ascending(
  List<HostThread> rows,
  int? Function(BridgeThreadPlacement) of,
) => _sorted(rows, of, descending: false);

List<HostThread> _sorted(
  List<HostThread> rows,
  int? Function(BridgeThreadPlacement) of, {
  required bool descending,
}) {
  int at(HostThread row) => of(row.thread.placement) ?? 0;
  return [...rows]..sort((a, b) {
    final byTime = descending ? at(b).compareTo(at(a)) : at(a).compareTo(at(b));
    return byTime != 0 ? byTime : a.thread.id.compareTo(b.thread.id);
  });
}

/// A choice in the snooze menu: the label, when it wakes and that moment.
class SnoozePreset {
  const SnoozePreset({
    required this.label,
    required this.whenLabel,
    required this.until,
  });

  final String label;
  final String whenLabel;
  final DateTime until;
}

/// The wake time that never comes: the thread stays snoozed until it is woken by hand.
final indefiniteSnoozeUntil = DateTime.utc(9999, 12, 31, 23, 59, 59);

/// T3 Code's snooze menu: its default presets that have not passed yet, soonest first and one
/// per wake minute, then Indefinitely.
List<SnoozePreset> snoozePresets(DateTime now) {
  final candidates = <SnoozePreset?>[
    _afterPreset(now, 60),
    _afterPreset(now, 180),
    _atPreset(now, daysAhead: 0, hour: 18, minute: 0, day: 'today'),
    _atPreset(now, daysAhead: 1, hour: 9, minute: 0, day: 'tomorrow'),
    _atPreset(
      now,
      daysAhead: _daysToMonday(now),
      hour: 9,
      minute: 0,
      day: 'monday',
    ),
  ];
  final presets = [for (final preset in candidates) ?preset];
  final order = [for (var i = 0; i < presets.length; i++) i]
    ..sort((a, b) {
      final byMinute = _minuteOf(presets[a]).compareTo(_minuteOf(presets[b]));
      return byMinute != 0 ? byMinute : a.compareTo(b);
    });
  final seen = <int>{};
  return [
    for (final i in order)
      if (seen.add(_minuteOf(presets[i]))) presets[i],
    SnoozePreset(
      label: 'Indefinitely',
      whenLabel: '',
      until: indefiniteSnoozeUntil,
    ),
  ];
}

int _minuteOf(SnoozePreset preset) =>
    preset.until.millisecondsSinceEpoch ~/ 60000;

SnoozePreset _afterPreset(DateTime now, int minutes) {
  final wake = now.add(Duration(minutes: minutes));
  return SnoozePreset(
    label: _durationLabel(minutes),
    whenLabel: _whenLabel(now, wake, namesDay: false),
    until: wake,
  );
}

SnoozePreset? _atPreset(
  DateTime now, {
  required int daysAhead,
  required int hour,
  required int minute,
  required String day,
}) {
  final wake = DateTime(now.year, now.month, now.day + daysAhead, hour, minute);
  if (!wake.isAfter(now)) return null;
  final label = switch ((daysAhead, day)) {
    (0, _) when hour < 12 => 'This morning',
    (0, _) when hour < 17 => 'This afternoon',
    (0, _) => 'This evening',
    (1, _) => 'Tomorrow',
    (_, 'monday') => 'Next week',
    _ => '',
  };
  return SnoozePreset(
    label: label,
    whenLabel: _whenLabel(
      now,
      wake,
      namesDay: !(daysAhead > 1 && day == 'monday'),
    ),
    until: wake,
  );
}

/// The days until the next Monday, as T3 Code counts them: a Monday is seven days away from Monday.
int _daysToMonday(DateTime now) {
  final days = (DateTime.monday - now.weekday % 7 + 7) % 7;
  return days == 0 ? 7 : days;
}

String _durationLabel(int minutes) {
  if (minutes % (24 * 60) == 0) {
    final days = minutes ~/ (24 * 60);
    return days == 1 ? 'In 1 day' : 'In $days days';
  }
  if (minutes % 60 == 0) {
    final hours = minutes ~/ 60;
    return hours == 1 ? 'In 1 hour' : 'In $hours hours';
  }
  return minutes == 1 ? 'In 1 minute' : 'In $minutes minutes';
}

String _whenLabel(DateTime now, DateTime wake, {required bool namesDay}) {
  final time = _clock(wake);
  final sameDay =
      wake.year == now.year && wake.month == now.month && wake.day == now.day;
  return namesDay || sameDay ? time : '${_weekdayShort(wake)} $time';
}

String _clock(DateTime moment) {
  final hour = moment.hour % 12 == 0 ? 12 : moment.hour % 12;
  final minute = moment.minute.toString().padLeft(2, '0');
  return '$hour:$minute ${moment.hour < 12 ? 'AM' : 'PM'}';
}

String _weekdayShort(DateTime moment) =>
    const ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun'][moment.weekday - 1];

/// How long until a snoozed thread wakes, as T3 Code's row shows it: minutes, hours or days.
String snoozeWakeLabel(int untilMs, DateTime now) {
  if (untilMs >= indefiniteSnoozeUntil.millisecondsSinceEpoch) return '∞';
  final nowMs = now.millisecondsSinceEpoch;
  if (untilMs <= nowMs) return 'now';
  final minutes = math.max(1, untilMs ~/ 60000 - nowMs ~/ 60000);
  if (minutes < 60) return '${minutes}m';
  if (minutes < 24 * 60) return '${(minutes / 60).ceil()}h';
  return '${(minutes / (24 * 60)).ceil()}d';
}
