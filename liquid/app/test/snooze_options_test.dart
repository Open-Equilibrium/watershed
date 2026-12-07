import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/host_settings.dart';
import 'package:liquid/src/settings/snooze_options.dart';

void main() {
  test('the snooze menu lists the options soonest first and leaves out a passed one', () {
    final now = DateTime(2026, 12, 7, 10);
    final passed = [
      ...defaultSnoozePresets,
      const BridgeSnoozePreset(
        kind: BridgeSnoozeKind.at,
        minutes: 0,
        day: BridgeSnoozeDay.today,
        time: '09:00',
      ),
    ];
    expect(snoozeMenuLabels(passed, now), [
      'In 1 hour',
      'In 3 hours',
      'This evening',
      'Tomorrow',
      'Next week',
      'Indefinitely',
    ]);
  });

  test(
    'the menu gives each option its wake time, and Indefinitely comes last',
    () {
      final now = DateTime(2026, 12, 8, 10);
      expect(
        [
          for (final item in snoozeMenu(defaultSnoozePresets, now))
            (item.label, item.when),
        ],
        [
          ('In 1 hour', '11:00\u202fAM'),
          ('In 3 hours', '1:00\u202fPM'),
          ('This evening', '6:00\u202fPM'),
          ('Tomorrow', '9:00\u202fAM'),
          ('Next week', 'Mon 9:00\u202fAM'),
          ('Indefinitely', ''),
        ],
      );
    },
  );

  test('the wake label counts minutes, hours and days, and an indefinite '
      'snooze shows ∞', () {
    final now = DateTime(2026, 12, 8, 10);
    final nowMs = now.millisecondsSinceEpoch;
    expect(snoozeWakeLabel(nowMs + 30 * 60000, now), '30m');
    expect(snoozeWakeLabel(nowMs + 90 * 60000, now), '2h');
    expect(snoozeWakeLabel(nowMs + 3 * 24 * 60 * 60000, now), '3d');
    expect(
      snoozeWakeLabel(indefiniteSnoozeUntil.millisecondsSinceEpoch, now),
      '∞',
    );
  });
}
