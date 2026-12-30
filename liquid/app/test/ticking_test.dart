import 'package:flutter/material.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/ticking.dart';
import 'package:liquid/src/format.dart';

void main() {
  test('A working time changes when it says, and not before', () {
    for (final ms in [0, 1, 999, 1000, 58001, 59000, 59999, 60000, 3599500]) {
      final change = ms + untilWorkingDurationChanges(ms);
      final shown = formatWorkingDuration(ms);
      expect(formatWorkingDuration(change - 1), shown, reason: '$ms');
      expect(formatWorkingDuration(change), isNot(shown), reason: '$ms');
    }
  });

  testWidgets('a label ticks on the whole second', (tester) async {
    final now = tester.binding.clock.now;
    final ticks = <int>{};
    await tester.pumpWidget(
      Ticking(
        since: now().millisecondsSinceEpoch - 3100,
        clock: now,
        builder: (context) {
          ticks.add(now().millisecond);
          return const SizedBox();
        },
      ),
    );
    for (var pumps = 0; pumps < 30; pumps++) {
      await tester.pump(const Duration(milliseconds: 100));
    }
    expect(ticks, {0});
  });
}
