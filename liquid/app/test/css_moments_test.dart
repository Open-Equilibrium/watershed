import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:intl/date_symbol_data_local.dart';
import 'package:liquid/src/app_locale.dart';
import 'package:liquid/src/format.dart';
import 'package:liquid/src/workspace/css/css_moments.dart';

import 'css_conformance/live.dart';

void main() {
  test('one parser checks what is picked, typed and rendered', () {
    for (final (kind, good, bad) in [
      ('date', '2024-02-29', '2026-02-29'),
      ('date', '12026-01-31', '0000-01-01'),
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

  setUpAll(initializeDateFormatting);
  for (final (locale, date, entry) in [
    ('de_DE', '31.12.2026', '30112025'),
    ('en_GB', '31/12/2026', '30112025'),
    ('en_US', '12/31/2026', '11302025'),
    ('ja_JP', '2026/12/31', '20251130'),
    ('sv_SE', '2026-12-31', '2025-11-30'),
  ]) {
    testWidgets('inline date and clock follow $locale across edits', (
      tester,
    ) async {
      final original = (systemFormats, clockIs24Hour);
      addTearDown(() {
        systemFormats = original.$1;
        clockIs24Hour = original.$2;
      });
      systemFormats = {'LC_TIME': '$locale.UTF-8'};
      clockIs24Hour = true;
      final app = await apps.open(
        tester,
        '<main><input className="d" type="datetime-local" defaultValue="2026-12-31T14:30" />'
        '<input className="t" type="time" defaultValue="23:55:30" /><input className="next" /></main>',
      );
      expect(app.text('d'), '$date, 14:30');
      expect(app.text('t'), '23:55:30');
      final width = app.rect(app.box('d')).width;
      await app.keys([tab, entry, tab, '0035']);
      expect(app.value('d'), '2025-11-30T00:35');
      await app.keys([tab]);
      expect(app.page.input.focusOf(app.box('t')).hasFocus, isTrue);
      await app.keys([LogicalKeyboardKey.arrowUp]);
      expect(app.value('t'), '00:55:30');
      clockIs24Hour = false;
      await app.keys([LogicalKeyboardKey.arrowUp]);
      expect(app.text('t'), contains('AM'));
      expect(app.text('d'), contains('AM'));
      expect(app.rect(app.box('d')).width, width);
    });
  }

  for (final heard in ['', ' onKeyDown={() => say(said + "k")}']) {
    testWidgets('typing ahead of the App loses no digit$heard', (tester) async {
      final original = (systemFormats, clockIs24Hour);
      addTearDown(() {
        systemFormats = original.$1;
        clockIs24Hour = original.$2;
      });
      systemFormats = {'LC_TIME': 'en_US.UTF-8'};
      clockIs24Hour = true;
      final app = await apps.open(
        tester,
        '<main$heard><input className="n" /><input className="d" type="date" />'
        '<input className="t" type="time" /><input className="m" /></main>',
      );
      app.page.input.focusOf(app.box('n')).requestFocus();
      await app.rest();
      for (final letter in '\t05142026\t0235\t17'.split('')) {
        await (letter == '\t'
            ? tester.sendKeyEvent(tab)
            : tester.sendKeyEvent(
                LogicalKeyboardKey(letter.codeUnitAt(0)),
                character: letter,
              ));
      }
      await app.rest();
      expect(app.value('d'), '2026-05-14');
      expect(app.value('t'), '02:35');
      expect(app.page.input.focusOf(app.box('m')).hasFocus, isTrue);
      if (heard.isNotEmpty) expect(app.value('m'), '17');
    });
  }

  testWidgets('Tab after a full part does not skip one, and Clear empties', (
    tester,
  ) async {
    final whole = clockIs24Hour;
    addTearDown(() => clockIs24Hour = whole);
    clockIs24Hour = false;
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
    await app.tap(app.parts('time', '-webkit-calendar-picker-indicator').first);
    await tester.tap(find.text('Clear'));
    await app.rest();
    expect(app.value('time'), '');
  });

  testWidgets(
    'hours are typed on the clock Liquid shows, never when read-only',
    (tester) async {
      addTearDown(() => clockIs24Hour = true);
      final app = await apps.open(
        tester,
        '<main><input className="t" type="time" defaultValue="13:45" />'
        '<input className="fixed" type="time" readOnly={true} defaultValue="13:45" /></main>',
      );
      for (final (whole, digits, time) in [
        (false, '3', '15:45'),
        (false, '230a', '02:30'),
        (false, '1230p', '12:30'),
        (true, '1435', '14:35'),
        (true, '0035', '00:35'),
        (true, '935', '09:35'),
        (true, '1235a', '00:35'),
      ]) {
        clockIs24Hour = whole;
        await app.tap(app.parts('t', '-webkit-datetime-edit-hour-field').first);
        await app.keys([digits]);
        expect(app.value('t'), time, reason: digits);
        await app.keys([LogicalKeyboardKey.escape]);
      }
      await app.tap(
        app.parts('fixed', '-webkit-datetime-edit-hour-field').first,
      );
      await app.keys(['09']);
      expect(app.value('fixed'), '13:45');
      await app.tap(app.parts('t', '-webkit-datetime-edit-hour-field').first);
      const clear = LogicalKeyboardKey.backspace;
      await app.keys([clear, LogicalKeyboardKey.tab, clear]);
      expect((app.value('t'), app.prop('t', 'part')), ('', null));
    },
  );
}
