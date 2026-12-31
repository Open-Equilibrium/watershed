import 'package:intl/intl.dart';

import '../rust/api/database.dart';
import 'cell_values.dart';
import 'table_cells.dart';

String saidText(List<BridgeSaid> said, NumberFormat numbers, String locale) => [
  for (final part in said)
    switch (part.kind) {
      .words || .name => part.text,
      .text => '“${part.text}”',
      .number => fieldNumberText(
        part.format,
        numbers,
        part.number,
        exact: true,
      ),
      .day => shownDay(part.text, locale),
    },
].join();

BridgeTypedNumber readNumber(
  BridgeNumberFormat? format,
  NumberFormat numbers,
  String typed,
) {
  final symbols = numbers.symbols;
  final (decimal, group) = (symbols.DECIMAL_SEP, symbols.GROUP_SEP);
  final zero = symbols.ZERO_DIGIT.codeUnitAt(0);
  BridgeTypedNumber read(String text) => typedNumber(
    text: .fromCharCodes([
      for (final unit in text.codeUnits)
        unit >= zero && unit < zero + 10 ? unit - zero + 0x30 : unit,
    ]),
    signs: [...signsOf(format, numbers), ?format?.currency],
    decimal: decimal,
    group: group,
    percent: format?.style == .percent,
  );
  final strict = read(typed);
  if (strict.number != null || strict.tooPrecise) return strict;
  final joined = read(typed.replaceAll(group, ''));
  final number = joined.number;
  return number != null &&
          fieldNumberText(format, numbers, number, exact: true, bare: true) ==
              typed.trim()
      ? joined
      : strict;
}

List<String> signsOf(BridgeNumberFormat? format, NumberFormat numbers) => [
  if (format?.style == .currency) currencySign(format!, numbers) else '',
  if (format?.style == .percent) '%' else '',
];
