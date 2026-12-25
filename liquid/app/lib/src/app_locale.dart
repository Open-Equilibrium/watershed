import 'dart:ui' show Locale;

import 'package:flutter_localizations/flutter_localizations.dart';

final appLanguages = kMaterialSupportedLanguages.intersection(
  kCupertinoSupportedLanguages,
);

Locale appLocale(Iterable<Locale>? preferred) =>
    preferred
        ?.where((locale) => appLanguages.contains(locale.languageCode))
        .firstOrNull ??
    const Locale('en');

int weekBeginsAfterMonday(Iterable<Locale> preferred) {
  late final int afterSunday;
  GlobalMaterialLocalizations.delegate
      .load(appLocale(preferred))
      .then((known) => afterSunday = known.firstDayOfWeekIndex);
  return (afterSunday - 1) % 7;
}
