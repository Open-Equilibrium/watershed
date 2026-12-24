import 'package:flutter/material.dart';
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

  testWidgets('Labels of work that began at different times change together, '
      'and only then ask for a frame', (tester) async {
    final frames = <DateTime>{};
    final starts = [
      for (var n = 0; n < 10; n++)
        tester.binding.clock
            .now()
            .subtract(Duration(minutes: 2, milliseconds: 3100 * n))
            .millisecondsSinceEpoch,
    ];
    await tester.pumpWidget(
      Directionality(
        textDirection: .ltr,
        child: Column(
          children: [
            for (final start in starts)
              Ticking(
                since: start,
                clock: tester.binding.clock.now,
                builder: (context) {
                  final now = tester.binding.clock.now();
                  frames.add(now);
                  return Text(
                    formatWorkingDuration(now.millisecondsSinceEpoch - start),
                  );
                },
              ),
          ],
        ),
      ),
    );
    frames.clear();
    for (var passed = 0; passed < 60000; passed += 50) {
      await tester.pump(const Duration(milliseconds: 50));
    }
    expect(find.text('3m'), findsNWidgets(10));
    expect(frames, hasLength(lessThanOrEqualTo(10)));
    expect({for (final frame in frames) frame.millisecond}, {0});
  });

  testWidgets('A label in its first minute counts every second', (
    tester,
  ) async {
    final start = tester.binding.clock.now();
    await tester.pumpWidget(
      Directionality(
        textDirection: .ltr,
        child: Ticking(
          since: start.millisecondsSinceEpoch,
          clock: tester.binding.clock.now,
          builder: (context) => Text(
            formatWorkingDuration(
              tester.binding.clock.now().difference(start).inMilliseconds,
            ),
          ),
        ),
      ),
    );
    for (final shown in ['1s', '2s', '3s']) {
      await tester.pump(const Duration(seconds: 1));
      expect(find.text(shown), findsOne);
    }
  });
}
