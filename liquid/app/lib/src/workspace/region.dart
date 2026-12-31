import 'package:flutter/widgets.dart';
import 'package:intl/intl.dart';

import '../rust/api/cells.dart';
import 'table_cells.dart';

NumberFormat numbersIn(BuildContext context) => .decimalPattern(
  intlLocale(Localizations.localeOf(context), NumberFormat.localeExists),
);

String daysIn(BuildContext context) =>
    intlLocale(Localizations.localeOf(context), DateFormat.localeExists);

BridgeRegion regionIn(BuildContext context) =>
    regionOf(.decimalPattern(numbersLocale(context)), daysLocale(context));

BridgeRegion regionOf(NumberFormat numbers, String days) {
  final symbols = numbers.symbols;
  final order = DateFormat.yMd(days).pattern ?? '';
  final names = DateFormat(null, days).dateSymbols;
  return BridgeRegion(
    decimal: symbols.DECIMAL_SEP,
    group: symbols.GROUP_SEP,
    dayFirst: order.indexOf('d') < order.indexOf('M'),
    currency:
        NumberFormat.simpleCurrency(locale: numbers.locale).currencyName ?? '',
    language: numbers.locale.split(RegExp('[_-]')).first,
    months: [...names.STANDALONEMONTHS, ...names.STANDALONESHORTMONTHS],
  );
}
