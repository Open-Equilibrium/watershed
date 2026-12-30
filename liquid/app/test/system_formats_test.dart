import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/app_locale.dart';
import 'package:liquid/src/workspace/region.dart';
import 'package:liquid/src/workspace/table_cells.dart';

import 'focus_kit.dart';

void main() {
  tearDown(() => systemFormats = const {});

  test('LC_ALL goes before the category, which goes before LANG', () {
    const dates = 'LC_TIME';
    for (final (formats, locale) in const [
      (<String, String>{}, null),
      ({'LANG': 'en_US.UTF-8'}, Locale('en', 'US')),
      ({'LANG': 'en_US.UTF-8', dates: 'de_DE.UTF-8'}, Locale('de', 'DE')),
      ({'LANG': 'en_US.UTF-8', dates: ''}, Locale('en', 'US')),
      ({'LANG': 'en_US.UTF-8', 'LC_NUMERIC': 'de_DE'}, Locale('en', 'US')),
      ({dates: 'de_DE.UTF-8', 'LC_ALL': 'fr_FR@euro'}, Locale('fr', 'FR')),
      ({dates: 'de'}, Locale('de')),
      ({'LANG': 'de_DE.UTF-8', 'LC_ALL': 'C.UTF-8'}, null),
      ({'LANG': 'POSIX'}, null),
    ]) {
      systemFormats = formats;
      expect(formatLocale(dates), locale, reason: '$formats');
    }
  });

  test('English of a country without formats of its own is British, '
      'only for dates', () {
    for (final (language, dates, afterMonday) in const [
      ('en_DK.UTF-8', Locale('en', 'GB'), 0),
      ('en_US.UTF-8', Locale('en', 'US'), 6),
      ('en_PH.UTF-8', Locale('en', 'PH'), 6),
      ('en', Locale('en'), 6),
    ]) {
      systemFormats = {'LANG': language};
      expect(formatLocale('LC_TIME'), dates);
      expect(weekBeginsAfterMonday(const []), afterMonday, reason: language);
    }
    systemFormats = const {'LANG': 'en_DK.UTF-8'};
    expect(formatLocale('LC_NUMERIC'), const Locale('en', 'DK'));
  });

  testWidgets('dates, the week and numbers follow the formats of the system, '
      'not the language of the interface', (tester) async {
    expect(weekBeginsAfterMonday(const [Locale('en', 'US')]), 6);
    late BuildContext context;
    await pumpApp(
      tester,
      Builder(
        builder: (built) {
          context = built;
          return const SizedBox();
        },
      ),
    );
    expect((daysLocale(context), numbersLocale(context)), ('en_US', 'en_US'));

    systemFormats = const {
      'LANG': 'en_US.UTF-8',
      'LC_TIME': 'en_GB.UTF-8',
      'LC_NUMERIC': 'de_DE.UTF-8',
    };
    expect(weekBeginsAfterMonday(const [Locale('en', 'US')]), 0);
    expect((daysLocale(context), numbersLocale(context)), ('en_GB', 'de'));
    final region = regionIn(context);
    expect((region.dayFirst, region.decimal, region.group), (true, ',', '.'));
  });
}
