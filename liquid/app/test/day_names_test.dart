import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/agents_section.dart' show nextRun;
import 'package:liquid/src/format.dart';
import 'package:liquid/src/workspace/history_dialog.dart' show dayOf;

void main() {
  void onEveryDay(void Function(DateTime now, DateTime Function(int) day) say) {
    for (var date = 1; date <= 365; date++) {
      for (final hour in [0, 3, 12, 23]) {
        say(
          DateTime(2026, 1, date, hour, 30),
          (away) => DateTime(2026, 1, date + away, 12),
        );
      }
    }
  }

  test('today, yesterday and tomorrow are named on every day of the year, '
      'also when the clocks change', () {
    const names = ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun'];
    onEveryDay((now, day) {
      String next(int away) => nextRun(day(away).millisecondsSinceEpoch, now);
      expect(
        [
          for (final away in [0, -1]) dayOf(day(away), now),
          for (final away in [0, 1, 2]) next(away),
          for (final away in [-1, 0, 1]) formatDayAware(day(away), now),
        ],
        [
          ...['Today', 'Yesterday'],
          ...['12:00', 'tomorrow 12:00', '${names[day(2).weekday - 1]} 12:00'],
          ...['yesterday at 12:00', '12:00', 'tomorrow at 12:00'],
        ],
        reason: '$now',
      );
      expect(
        [
          for (final away in [-2, 1]) dayOf(day(away), now),
        ],
        everyElement(isNot(anyOf('Today', 'Yesterday'))),
        reason: '$now',
      );
    });
  });

  test('a day of another year names its year', () {
    String said(DateTime at) => dayOf(at, .new(2026, 5, 1));
    expect(said(.new(2026, 1, 1)), 'Jan 1');
    expect(said(.new(2025, 12, 31)), 'Dec 31, 2025');
  });
}
