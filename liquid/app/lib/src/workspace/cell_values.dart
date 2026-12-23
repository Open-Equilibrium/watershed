import 'package:intl/intl.dart';

import '../rust/api/database.dart';
import '../rust/api/media.dart';

const emptyValue = BridgeCell(
  links: [],
  kind: .empty,
  number: 0,
  checked: false,
  files: [],
);

BridgeCell textValue(BridgeCellKind kind, String text) =>
    _cell(kind, text: text);

BridgeCell numberValue(num number) => _cell(.number, number: number.toDouble());

BridgeCell checkedValue(bool checked) => _cell(.checkbox, checked: checked);

BridgeCell filesValue(List<BridgeMedia> files) => _cell(.files, files: files);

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

DateFormat shownDays(String locale) => .yMMMd(locale);

final storedDays = DateFormat('yyyy-MM-dd', 'en_US');

({BridgeFieldKind kind, BridgeCell cell})? firstValueKind(
  String typed,
  NumberFormat numbers,
  String locale,
) {
  final text = typed.trim();
  switch (text.toLowerCase()) {
    case 'true' || 'yes':
      return (kind: .checkbox, cell: checkedValue(true));
    case 'false' || 'no':
      return (kind: .checkbox, cell: checkedValue(false));
  }
  if (parseDay(text, locale) case final day?) {
    return (kind: .date, cell: textValue(.date, storedDays.format(day)));
  }
  if (numbers.tryParse(text) case final number?) {
    return (kind: .number, cell: numberValue(number));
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
