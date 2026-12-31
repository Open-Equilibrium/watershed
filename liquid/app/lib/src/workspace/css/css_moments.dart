import 'dart:math' as math;

import 'css_box.dart';
import 'css_input.dart';
import 'css_kinds.dart';

const _least = {'month': 1, 'day': 1, 'year': 1, 'hour': 1, 'week': 1};
const _most = {
  'month': 12,
  'day': 31,
  'year': 275760,
  'hour': 12,
  'minute': 59,
  'second': 59,
  'millisecond': 999,
  'week': 53,
};
const _months = [
  'january',
  'february',
  'march',
  'april',
  'may',
  'june',
  'july',
  'august',
  'september',
  'october',
  'november',
  'december',
];

typedef MomentWords = Map<String, String?>;

final class Moment() {
  int at = 0;
  String typed = '';
  bool advanced = false;
  MomentWords? held;
  int sent = 0;
}

final class CssMoments(final CssInput input) {
  final _all = <Object, Moment>{};

  static List<Box> parts(Box box) => [
    for (final part in box.all)
      if (part.props['field'] == 'ampm' || _most[part.props['field']] != null)
        part,
  ];

  Moment _of(Box box) => _all.putIfAbsent(box.token, Moment.new);

  MomentWords _words(Box box) {
    final moment = _of(box);
    if (moment.held case final held?
        when input.events.answered.value < moment.sent) {
      return held;
    }
    moment.held = null;
    return {
      for (final part in parts(box))
        '${part.props['field']}': _sound(part.word('value')),
    };
  }

  static String? _sound(String? word) =>
      word == 'AM' || word == 'PM' || int.tryParse(word ?? '') != null
      ? word
      : null;

  Box? picked(Box box) {
    final all = parts(box);
    if (all.isEmpty || box.disabled) return null;
    return all[_of(box).at.clamp(0, all.length - 1)];
  }

  void point(Box box, Box hit) {
    final at = parts(box).indexOf(hit);
    if (at >= 0) _go(box, at);
  }

  void _go(Box box, int at) {
    _of(box)
      ..advanced = false
      ..at = at
      ..typed = '';
    input.marked();
  }

  bool tab(Box box, {required bool back}) {
    final moment = _of(box);
    if (!back && moment.advanced) {
      moment.advanced = false;
      return true;
    }
    return move(box, back ? -1 : 1);
  }

  bool move(Box box, int by) {
    final next = _of(box).at + by;
    if (next < 0 || next >= parts(box).length) return false;
    _go(box, next);
    return true;
  }

  bool key(Box box, String name) {
    if (name.length == 1 ||
        name.startsWith('Arrow') ||
        name == 'Backspace' ||
        name == 'Delete') {
      _of(box).advanced = false;
    }
    switch (name) {
      case 'ArrowLeft':
        move(box, -1);
      case 'ArrowRight':
        move(box, 1);
      case 'ArrowUp' || 'ArrowDown':
        _turn(box, name == 'ArrowUp' ? 1 : -1);
      case 'Backspace' || 'Delete':
        _of(box).typed = '';
        _set(box, null);
      case _ when name.length == 1:
        return _type(box, name.toLowerCase());
      default:
        return false;
    }
    return true;
  }

  String _field(Box box) => '${picked(box)?.props['field']}';

  void _set(Box box, String? value) {
    if (box.props['readOnly'] == true) return;
    write(box, {..._words(box), _field(box): value});
  }

  void write(Box box, MomentWords words) {
    final (:value, :part) = composed(box.kind, words);
    _of(box)
      ..held = words
      ..sent = input.changed(box, {'value': value, 'part': part});
  }

  void _turn(Box box, int by) {
    final field = _field(box);
    final now = _words(box)[field];
    _of(box).typed = '';
    if (field == 'ampm') return _set(box, now == 'AM' ? 'PM' : 'AM');
    final (least, most) = (_least[field] ?? 0, _most[field]!);
    final held = int.tryParse(now ?? '');
    final count = most - least + 1;
    final next = held != null
        ? (held - least + by) % count + least
        : field == 'year'
        ? DateTime.now().year
        : by > 0
        ? least
        : most;
    _set(box, '$next');
  }

  bool _type(Box box, String letter) {
    final moment = _of(box);
    final field = _field(box);
    if (field == 'ampm') {
      if (letter != 'a' && letter != 'p') return false;
      _set(box, letter == 'a' ? 'AM' : 'PM');
      return true;
    }
    final digit = int.tryParse(letter);
    if (digit == null) {
      if (field != 'month' || box.kind != 'month') return false;
      final typed = moment.typed + letter;
      final at = _months.indexWhere((month) => month.startsWith(typed));
      if (at < 0) return false;
      moment.typed = typed;
      _set(box, '${at + 1}');
      return true;
    }
    final hour = field == 'hour';
    final least = _least[field] ?? 0;
    final most = hour ? 23 : _most[field]!;
    var typed = moment.typed + letter;
    if (int.parse(typed) > most) typed = letter;
    final value = int.parse(typed);
    if (hour && (value > 0 || typed == '00')) {
      final words = _words(box);
      write(box, {
        ...words,
        'hour': '${value % 12 == 0 ? 12 : value % 12}',
        'ampm': value >= 12 ? 'PM' : 'AM',
      });
    } else if (value >= least) {
      _set(box, '$value');
    }
    moment.typed = typed;
    final full = typed.length >= '$most'.length || value * 10 > most;
    if (full) {
      moment.typed = '';
      moment.advanced = move(box, 1);
    }
    return true;
  }
}

({String value, String part}) composed(String kind, MomentWords words) {
  if (words.values.every((word) => word == null)) return (value: '', part: '');
  if (words.values.every((word) => word != null)) {
    final value = _written(kind, words);
    if (parseMoment(kind, value) != null) return (value: value, part: '');
  }
  return (
    value: '',
    part: [
      for (final MapEntry(:key, :value) in words.entries) '$key=${value ?? ''}',
    ].join(';'),
  );
}

String _two(String? word) => (word ?? '').padLeft(2, '0');

String _written(String kind, MomentWords words) {
  final year = (words['year'] ?? '').padLeft(4, '0');
  final month = _two(words['month']);
  switch (kind) {
    case 'month':
      return '$year-$month';
    case 'week':
      return '$year-W${_two(words['week'])}';
    case 'time':
      return _clock(words);
  }
  final date = '$year-$month-${_two(words['day'])}';
  return kind == 'date' ? date : '${date}T${_clock(words)}';
}

String _clock(MomentWords words) {
  final hour =
      int.parse(words['hour']!) % 12 + (words['ampm'] == 'PM' ? 12 : 0);
  final part = words['millisecond'];
  final second = words['second'] ?? (part == null ? null : '0');
  return [
    _two('$hour'),
    _two(words['minute']),
    if (second != null)
      _two(second) + (part == null ? '' : '.${part.padLeft(3, '0')}'),
  ].join(':');
}

List<String> timesOf(Box box) {
  int? minutes(Object? text) {
    final time = parseMoment('time', '$text');
    return time == null ? null : time.hour * 60 + time.minute;
  }

  final least = minutes(box.props['min']) ?? 0;
  final most = minutes(box.props['max']) ?? 24 * 60 - 1;
  final step = math.max(
    30,
    ((num.tryParse('${box.props['step']}') ?? 0) / 60).ceil(),
  );
  return [
    for (var at = least; at <= most; at += step)
      '${_two('${at ~/ 60}')}:${_two('${at % 60}')}',
  ];
}

const _date = r'(\d{4,6})-(\d\d)-(\d\d)';
const _time = r'(\d\d):(\d\d)(?::(\d\d)(?:\.(\d{1,3}))?)?';
final _formats = {
  'time': RegExp('^$_time\$'),
  'date': RegExp('^$_date\$'),
  'datetime-local': RegExp('^${_date}T$_time\$'),
  'week': RegExp(r'^(\d{4,6})-W(\d\d)$'),
  'month': RegExp(r'^(\d{4,6})-(\d\d)$'),
};

DateTime? parseMoment(String kind, String value) {
  final match = _formats[kind]?.firstMatch(value);
  if (match == null) return null;
  int read(int i, [int fallback = 0]) =>
      i <= match.groupCount && match[i] != null
      ? int.parse(match[i]!)
      : fallback;
  final clock = kind == 'time';
  final year = clock ? 2000 : read(1);
  if (year < 1 || year > _most['year']!) return null;
  try {
    if (kind == 'week') {
      final first = DateTime.utc(year, 1, 4);
      final monday = DateTime.utc(
        year,
        1,
        5 - first.weekday + (read(2) - 1) * 7,
      );
      return dayIn(kind, monday, '') == value ? monday : null;
    }
    final month = clock ? 1 : read(2);
    final day = clock ? 1 : read(3, 1);
    final at = clock ? 1 : 4;
    final hour = read(at);
    final minute = read(at + 1);
    final second = read(at + 2);
    if (hour > 23 || minute > 59 || second > 59) return null;
    final fraction = match.groupCount < at + 3 ? null : match[at + 3];
    final date = DateTime.utc(
      year,
      month,
      day,
      hour,
      minute,
      second,
      int.parse((fraction ?? '').padRight(3, '0')),
    );
    return date.year == year && date.month == month && date.day == day
        ? date
        : null;
  } on ArgumentError {
    return null;
  }
}

String dayIn(String kind, DateTime day, String before) {
  final year = '${day.year}'.padLeft(4, '0');
  final month = '$year-${_two('${day.month}')}';
  final date = '$month-${_two('${day.day}')}';
  switch (kind) {
    case 'month':
      return month;
    case 'week':
      final middle = DateTime.utc(
        day.year,
        day.month,
        day.day + 4 - day.weekday,
      );
      final start = DateTime.utc(middle.year);
      final week = middle.difference(start).inDays ~/ 7 + 1;
      return '${'${middle.year}'.padLeft(4, '0')}-W${_two('$week')}';
    case 'datetime-local':
      final now = DateTime.now();
      final time = before.contains('T')
          ? before.split('T').last
          : '${_two('${now.hour}')}:${_two('${now.minute}')}';
      return '${date}T$time';
  }
  return date;
}
