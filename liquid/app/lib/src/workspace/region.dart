import 'package:flutter/widgets.dart';
import 'package:intl/intl.dart';

import '../rust/api/cells.dart';
import 'table_cells.dart';

BridgeRegion regionIn(BuildContext context) {
  final locale = Localizations.localeOf(context);
  return regionOf(
    .decimalPattern(intlLocale(locale, NumberFormat.localeExists)),
    intlLocale(locale, DateFormat.localeExists),
  );
}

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
