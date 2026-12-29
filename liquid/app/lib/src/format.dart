import 'package:intl/intl.dart';

String formatDuration(int ms) {
  if (ms < 1000) return '$ms ms';
  if (ms < 59950) return '${(ms / 1000).toStringAsFixed(1)} s';
  final seconds = ms < 60000 ? 60 : ms ~/ 1000;
  String two(int value) => value.toString().padLeft(2, '0');
  final hours = seconds ~/ 3600;
  if (hours > 0) return '${hours}h ${two(seconds % 3600 ~/ 60)}m';
  return '${seconds ~/ 60}m ${two(seconds % 60)}s';
}

String formatElapsed(int ms) {
  if (ms < 1000) return '${ms < 1 ? 0 : ms}ms';
  if (ms < 10000) return '${(ms / 100).round() / 10}s';
  final seconds = (ms / 1000).round();
  if (seconds < 60) return '${seconds}s';
  final hours = seconds ~/ 3600;
  final minutes = seconds % 3600 ~/ 60;
  final rest = seconds % 60;
  if (hours == 0) return '${minutes}m ${rest}s';
  if (minutes > 0) return '${hours}h ${minutes}m ${rest}s';
  return rest > 0 ? '${hours}h ${rest}s' : '${hours}h';
}

String formatWorkingDuration(int ms) {
  final seconds = ms < 0 ? 0 : ms ~/ 1000;
  if (seconds < 60) return '${seconds}s';
  final minutes = seconds ~/ 60;
  if (minutes < 60) return '${minutes}m';
  return '${minutes ~/ 60}h ${minutes % 60}m';
}

int untilWorkingDurationChanges(int ms) {
  final unit = ms < 60000 ? 1000 : 60000;
  return unit - ms % unit;
}

String formatTimeLeft(Duration left) {
  final hours = (left.inMinutes / 60).ceil().clamp(1, 24 * 365);
  final (count, unit) = hours < 24
      ? (hours, 'hour')
      : ((hours / 24).ceil(), 'day');
  return '$count $unit${count == 1 ? '' : 's'} left';
}

String formatTokens(int count) {
  if (count < 1000) return '$count';
  if (count < 999500) return '${(count / 1000).toStringAsPrecision(3)} k';
  final millions = count / 1e6;
  return millions < 999.5
      ? '${millions.toStringAsPrecision(3)} M'
      : '${millions.round()} M';
}

String formatBytes(int bytes) {
  if (bytes < 1024) return '$bytes B';
  const units = ['KB', 'MB', 'GB', 'TB'];
  var value = bytes / 1024;
  var unit = 0;
  while (unit < units.length - 1 && _roundedBytes(value).$1 >= 1024) {
    value /= 1024;
    unit++;
  }
  final (rounded, digits) = _roundedBytes(value);
  return '${rounded.toStringAsFixed(digits)} ${units[unit]}';
}

(double, int) _roundedBytes(double value) {
  final two = double.parse(value.toStringAsFixed(2));
  if (two < 10) return (two, 2);
  final one = double.parse(value.toStringAsFixed(1));
  if (one < 100) return (one, 1);
  return (double.parse(value.toStringAsFixed(0)), 0);
}

String formatPercent(double fraction) =>
    '${(fraction.clamp(0.0, 1.0) * 100).round()}%';

String formatShare(int part, int whole) =>
    whole == 0 ? '0%' : '${(part * 100 / whole).round()}%';

bool clockIs24Hour = true;

bool usageShownAsUsed = false;

int shownUsage(int remaining) => usageShownAsUsed ? 100 - remaining : remaining;

String get shownUsageWord => usageShownAsUsed ? 'used' : 'left';

String dayAndClock(DateTime at) {
  final now = DateTime.now();
  final today = (at.year, at.month, at.day) == (now.year, now.month, now.day);
  final day = today ? 'today' : '${shortMonth(at)} ${at.day}, ${at.year}';
  return '$day ${formatClock(at)}';
}

String formatClock(DateTime at) {
  final minute = at.minute.toString().padLeft(2, '0');
  if (clockIs24Hour) return '${at.hour.toString().padLeft(2, '0')}:$minute';
  return '${_hour12(at)}:$minute ${_period(at)}';
}

String formatHour(DateTime at) => clockIs24Hour
    ? '${at.hour.toString().padLeft(2, '0')}:00'
    : '${_hour12(at)} ${_period(at)}';

int _hour12(DateTime at) => at.hour % 12 == 0 ? 12 : at.hour % 12;

String _period(DateTime at) => at.hour < 12 ? 'AM' : 'PM';

String formatClockMs(int ms) => formatClock(.fromMillisecondsSinceEpoch(ms));

const monthNames = [
  'January',
  'February',
  'March',
  'April',
  'May',
  'June',
  'July',
  'August',
  'September',
  'October',
  'November',
  'December',
];

String shortMonth(DateTime at) => monthNames[at.month - 1].substring(0, 3);

int calendarDay(DateTime at) =>
    DateTime.utc(at.year, at.month, at.day).millisecondsSinceEpoch ~/ 86400000;

String formatDayAware(DateTime at, DateTime now) {
  final time = formatClock(at);
  final year = at.year == now.year ? '' : ' ${at.year}';
  return switch (calendarDay(at) - calendarDay(now)) {
    0 => time,
    -1 => 'yesterday at $time',
    1 => 'tomorrow at $time',
    _ => '${at.day} ${shortMonth(at)}$year $time',
  };
}

String formatDate(DateTime at) => '${at.day} ${shortMonth(at)} ${at.year}';

String formatFullTime(DateTime at) =>
    '${formatClock(at)}, ${at.day} ${monthNames[at.month - 1]} ${at.year}';

String? formatUntil(int? atMs) {
  if (atMs == null) return null;
  final left = atMs - DateTime.now().millisecondsSinceEpoch;
  return left > 0 ? formatDuration(left) : null;
}

String formatAgo(int ms, DateTime now) {
  final ago = now.difference(.fromMillisecondsSinceEpoch(ms));
  String count(int value, String unit) =>
      '$value $unit${value == 1 || unit == 'h' || unit == 'min' ? '' : 's'} ago';
  return switch (ago.inMinutes) {
    < 1 => 'now',
    < 60 => count(ago.inMinutes, 'min'),
    < 60 * 24 => count(ago.inHours, 'h'),
    < 60 * 24 * 14 => count(ago.inDays, 'day'),
    < 60 * 24 * 60 => count(ago.inDays ~/ 7, 'week'),
    < 60 * 24 * 365 => count(ago.inDays ~/ 30, 'month'),
    _ => count(ago.inDays ~/ 365, 'year'),
  };
}

final _grouped = NumberFormat.decimalPattern('en_US');

String grouped(int count) => _grouped.format(count);

String counted(int count, String noun, [String? nouns]) =>
    '${grouped(count)} ${count == 1 ? noun : nouns ?? '${noun}s'}';

String forAll(String label, int rows) =>
    rows > 1 ? '$label for all $rows rows' : label;

String plural(int count, String noun, [String? nouns]) =>
    '$count ${count == 1 ? noun : nouns ?? '${noun}s'}';

String joinedWithAnd(List<String> parts) => switch (parts) {
  [] => '',
  [final only] => only,
  [final first, final second] => '$first and $second',
  _ => '${parts.sublist(0, parts.length - 1).join(', ')}, and ${parts.last}',
};

String capitalized(String text) =>
    '${text[0].toUpperCase()}${text.substring(1)}';
