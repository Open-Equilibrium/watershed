import 'package:flutter/material.dart';
import 'package:flutter_localizations/flutter_localizations.dart';

const closeArea = 'Close';

final appLanguages = kMaterialSupportedLanguages.intersection(
  kCupertinoSupportedLanguages,
);

Locale appLocale(Iterable<Locale>? preferred) =>
    preferred
        ?.where((locale) => appLanguages.contains(locale.languageCode))
        .firstOrNull ??
    const Locale('en');

Map<String, String> systemFormats = const {};

final _englishWithFormats = 'AU CA GB IE IN NZ PH SG US ZA'.split(' ');

Locale? formatLocale(String category) {
  final named = ['LC_ALL', category, 'LANG']
      .map((name) => systemFormats[name] ?? '')
      .where((value) => value.isNotEmpty)
      .firstOrNull;
  final parts = RegExp(r'^([a-z]{2,3})(?:_([A-Z]{2}))?(?=[.@]|$)')
      .firstMatch(named ?? '');
  if (parts == null) return null;
  final country = parts[2];
  final british =
      category == 'LC_TIME' &&
      parts[1] == 'en' &&
      country != null &&
      !_englishWithFormats.contains(country);
  return Locale(parts[1]!, british ? 'GB' : country);
}

int weekBeginsAfterMonday(Iterable<Locale> preferred) {
  late final int afterSunday;
  GlobalMaterialLocalizations.delegate
      .load(appLocale([?formatLocale('LC_TIME'), ...preferred]))
      .then((known) => afterSunday = known.firstDayOfWeekIndex);
  return (afterSunday - 1) % 7;
}

class const EnglishNames()
    extends LocalizationsDelegate<MaterialLocalizations> {
  @override
  bool isSupported(Locale locale) =>
      GlobalMaterialLocalizations.delegate.isSupported(locale);

  @override
  Future<MaterialLocalizations> load(Locale locale) =>
      GlobalMaterialLocalizations.delegate.load(locale).then(_Names.new);

  @override
  bool shouldReload(EnglishNames old) => false;
}

class _Names(final MaterialLocalizations _device)
    extends DefaultMaterialLocalizations {
  @override
  String get modalBarrierDismissLabel => closeArea;

  @override
  String formatMediumDate(DateTime date) => _device.formatMediumDate(date);

  @override
  int get firstDayOfWeekIndex => _device.firstDayOfWeekIndex;

  @override
  ScriptCategory get scriptCategory => _device.scriptCategory;

  @override
  String get cutButtonLabel => _device.cutButtonLabel;

  @override
  String get copyButtonLabel => _device.copyButtonLabel;

  @override
  String get pasteButtonLabel => _device.pasteButtonLabel;

  @override
  String get selectAllButtonLabel => _device.selectAllButtonLabel;

  @override
  String get lookUpButtonLabel => _device.lookUpButtonLabel;

  @override
  String get searchWebButtonLabel => _device.searchWebButtonLabel;

  @override
  String get shareButtonLabel => _device.shareButtonLabel;
}
