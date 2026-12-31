import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:liquid/src/workspace/css/css_moments.dart';

import 'css_conformance/live.dart';

void main() {
  test('the same parser checks picker, keyboard and render values', () {
    for (final (kind, good, bad) in [
      ('date', '2024-02-29', '2026-02-29'),
      ('time', '23:59:59.1', '24:00'),
      ('datetime-local', '2024-02-29T11:22', '2024-02-29T11:60'),
      ('week', '2026-W53', '2025-W53'),
      ('month', '2026-12', '2026-13'),
    ]) {
      expect(parseMoment(kind, good), isNotNull, reason: good);
      expect(parseMoment(kind, bad), isNull, reason: bad);
    }
  });
  final apps = LiveApps()..start();
  const tab = LogicalKeyboardKey.tab;

  testWidgets('Tab after a full date part keeps the next part ready', (
    tester,
  ) async {
    final app = await apps.open(
      tester,
      '<main><input className="day" type="date" /><input className="time" type="time" /></main>',
    );
    await app.tap(app.parts('day', '-webkit-datetime-edit-month-field').first);
    await app.keys(['12', tab, '30', tab, '2026', tab]);
    expect(app.value('day'), '2026-12-30');
    expect(app.page.input.focusOf(app.box('time')).hasFocus, isTrue);
    await app.keys(['02', tab, '35', tab, 'p']);
    expect(app.value('time'), '14:35');
  });

  testWidgets('a time picker clears the entire value', (tester) async {
    final app = await apps.open(
      tester,
      '<input className="t" type="time" defaultValue="00:00" />',
    );
    await app.tap(app.parts('t', '-webkit-calendar-picker-indicator').first);
    await tester.tap(find.text('Clear'));
    await app.rest();
    expect(app.value('t'), '');
  });

  testWidgets(
    '24-hour digits and explicit AM and PM give the App the same clock',
    (tester) async {
      final app = await apps.open(
        tester,
        '<input className="t" type="time" />',
      );
      for (final (digits, time) in [
        ('1435', '14:35'),
        ('0035', '00:35'),
        ('1235p', '12:35'),
        ('1235a', '00:35'),
      ]) {
        await app.tap(app.parts('t', '-webkit-datetime-edit-hour-field').first);
        await app.keys([digits]);
        expect(app.value('t'), time, reason: digits);
      }
    },
  );
}
