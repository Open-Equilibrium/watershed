import 'package:intl/intl.dart';

import '../rust/api/database.dart';
import '../rust/api/media.dart';

const emptyValue = BridgeCell(
  links: [],
  kind: BridgeCellKind.empty,
  number: 0,
  checked: false,
  files: [],
);

BridgeCell textValue(BridgeCellKind kind, String text) =>
    _cell(kind, text: text);

BridgeCell numberValue(num number) =>
    _cell(BridgeCellKind.number, number: number.toDouble());

BridgeCell checkedValue(bool checked) =>
    _cell(BridgeCellKind.checkbox, checked: checked);

BridgeCell filesValue(List<BridgeMedia> files) =>
    _cell(BridgeCellKind.files, files: files);

BridgeCell _cell(
  BridgeCellKind kind, {
  String? text,
  double number = 0,
  bool checked = false,
  List<BridgeMedia> files = const [],
}) => BridgeCell(
  links: const [],
  kind: kind,
  text: text,
  number: number,
  checked: checked,
  files: files,
);

DateFormat shownDays(String locale) => DateFormat.yMMMd(locale);

final storedDays = DateFormat('yyyy-MM-dd', 'en_US');

({BridgeFieldKind kind, BridgeCell cell})? firstValueKind(
  String typed,
  NumberFormat numbers,
  String locale,
) {
  final text = typed.trim();
  switch (text.toLowerCase()) {
    case 'true' || 'yes':
      return (kind: BridgeFieldKind.checkbox, cell: checkedValue(true));
    case 'false' || 'no':
      return (kind: BridgeFieldKind.checkbox, cell: checkedValue(false));
  }
  if (parseDay(text, locale) case final day?) {
    return (
      kind: BridgeFieldKind.date,
      cell: textValue(BridgeCellKind.date, storedDays.format(day)),
    );
  }
  if (numbers.tryParse(text) case final number?) {
    return (kind: BridgeFieldKind.number, cell: numberValue(number));
  }
  return null;
}

DateTime? parseDay(String typed, String locale) {
  for (final format in [
    DateFormat.yMd(locale),
    shownDays(locale),
    storedDays,
  ]) {
    try {
      final day = format.parseStrict(typed.trim());
      return day.year >= 1000 && day.year <= 9999 ? day : null;
    } on FormatException {
      continue;
    } on ArgumentError {
      continue;
    }
  }
  return null;
}
