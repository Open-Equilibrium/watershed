import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/session.dart';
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
}
