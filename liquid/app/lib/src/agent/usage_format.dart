import 'package:intl/intl.dart';

import '../format.dart';

final _usd = NumberFormat.currency(
  locale: 'en_US',
  symbol: r'$',
  decimalDigits: 2,
);

final _day = DateFormat('MMM d', 'en_US');

final _isoDay = DateFormat('yyyy-MM-dd', 'en_US');

String formatUsd(num value) => _usd.format(value);

String formatUsageShare(double share) {
  final percent = share * 100;
  if (percent > 0 && percent < 0.1) return '<0.1%';
  if (percent < 100 && percent > 99.9) return '>99.9%';
  return '${percent.toStringAsFixed(1)}%';
}

String formatDayShort(String day) => switch (DateTime.tryParse(day)) {
  final date? => _day.format(date),
  null => day,
};

DateTime? _local(String instant) => DateTime.tryParse(instant)?.toLocal();

typedef UsageClock = ({DateTime wall, String zone});

UsageClock _localClock(DateTime instant) {
  final at = instant.toLocal();
  return (wall: at, zone: at.timeZoneName);
}

String formatUsageHour(
  String start, [
  UsageClock Function(DateTime instant) clock = _localClock,
]) {
  final instant = DateTime.tryParse(start);
  if (instant == null) return start;
  final (:wall, :zone) = clock(instant);
  final repeated = [-1, 1].any((hours) {
    final other = clock(instant.add(Duration(hours: hours))).wall;
    return other.hour == wall.hour && other.day == wall.day;
  });
  return repeated ? '${formatHour(wall)} $zone' : formatHour(wall);
}

String formatUsageMoment(String instant) => switch (_local(instant)) {
  final at? => '${_day.format(at)}, ${formatHour(at)}',
  null => instant,
};

String formatRelativeHour(String start, String? reference) {
  final at = _local(start);
  final until = reference == null ? null : _local(reference);
  if (at != null && until != null) {
    final ago = DateTime.utc(
      until.year,
      until.month,
      until.day,
    ).difference(DateTime.utc(at.year, at.month, at.day)).inDays;
    if (ago == 0) return '${formatUsageHour(start)} today';
    if (ago == 1) return '${formatUsageHour(start)} yesterday';
  }
  return formatUsageMoment(start);
}

List<String> enumerateDays(String since, String until) {
  final first = DateTime.tryParse('${since}T00:00:00Z');
  final last = DateTime.tryParse('${until}T00:00:00Z');
  if (first == null || last == null) return const [];
  return [
    for (
      var day = first;
      !day.isAfter(last);
      day = day.add(const Duration(days: 1))
    )
      _isoDay.format(day),
  ];
}

List<String> enumerateHours(String since, String until) {
  final first = DateTime.tryParse(since);
  final end = DateTime.tryParse(until);
  if (first == null || end == null) return const [];
  return [
    for (
      var hour = first.toUtc();
      hour.isBefore(end);
      hour = hour.add(const Duration(hours: 1))
    )
      hour.toIso8601String(),
  ];
}

String breakdownHourLabel(String start, List<String> hours) {
  if (hours.length > 1 &&
      formatUsageHour(hours.first) == formatUsageHour(hours.last) &&
      (start == hours.first || start == hours.last)) {
    return formatUsageMoment(start);
  }
  return formatUsageHour(start);
}
