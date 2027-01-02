import 'package:intl/intl.dart';

import '../format.dart';
import '../rust/api/database.dart';
import '../rust/api/media.dart';
import 'lookup.dart';
import '../rust/api/cells.dart' show typedDate;
import 'region.dart';
import 'table_cells.dart' show readNumber;
import '../rust/third_party/liquid_core.dart';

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

BridgeCell optionsValue(List<String> options) =>
    options.isEmpty ? emptyValue : _cell(.options, options: options);

BridgeCell linksValue(List<BridgeLinkedRow> links) =>
    _cell(.links, links: links);

List<String> heldValues(BridgeCell? cell) => switch (cell?.kind) {
  .select => [?cell!.text],
  .options => cell!.options,
  .links => [for (final link in cell!.links) link.id],
  _ => const [],
};

String? heldName(BridgeField field, BridgeCell? held, String id) =>
    field.options.byId(id)?.name ??
    held?.links.where((link) => link.id == id).firstOrNull?.name;

int nextColor(BridgeField field) =>
    ((field.options.lastOrNull?.color ?? -1) + 1) % 10;

String groupKey(BridgeCell value) => [
  value.kind.name,
  ?value.text,
  if (value.kind == .number) value.number,
  if (value.checked) value.checked,
  for (final link in value.links) link.id,
].join(' ');

bool sameGroup(BridgeCell a, BridgeCell b) => groupKey(a) == groupKey(b);

BridgeCell unnamed(BridgeCell value) => value.links.isEmpty
    ? value
    : _cell(
        .links,
        links: [
          for (final link in value.links)
            BridgeLinkedRow(id: link.id, name: ''),
        ],
      );

BridgeCell toggledValue(BridgeField field, BridgeCell? value, String option) {
  final held = heldValues(value);
  return optionsValue([
    for (final known in field.options)
      if (held.contains(known.id) != (known.id == option)) known.id,
  ]);
}

bool matchesSeveral(BridgeMatch match) => switch (match) {
  .anyOf || .allOf || .noneOf => true,
  _ => false,
};

BridgeCell _cell(
  BridgeCellKind kind, {
  String? text,
  double number = 0,
  bool checked = false,
  List<BridgeMedia> files = const [],
  List<String> options = const [],
  List<BridgeLinkedRow> links = const [],
}) => BridgeCell(
  links: links,
  options: options,
  kind: kind,
  text: text,
  number: number,
  checked: checked,
  files: files,
);

DateFormat shownDays(String locale) => .yMMMd(locale);

DateTime? civilDay(String? stored) => stored == null
    ? null
    : DateTime.tryParse('${stored.split('T').first}T00:00Z');

String shownDay(String stored, String locale) => switch (civilDay(stored)) {
  final day? => shownDays(locale).format(day),
  null => stored,
};

BridgeCell? dayOrNull(String? stored) =>
    stored == null || stored.isEmpty ? null : textValue(.date, stored);

String steppedDay(String shown, int by, String locale) {
  final now = DateTime.now();
  final from = parseDay(shown, locale) ?? .utc(now.year, now.month, now.day);
  return shownDays(locale).format(from.add(Duration(days: by)));
}

final storedDays = DateFormat('yyyy-MM-dd', 'en_US');

DateTime? parseDay(String typed, String locale) =>
    civilDay(dateInput(typed, locale));

String zonePlace(String zone) => zone.split('/').last.replaceAll('_', ' ');

String dateText(String value, DateFormat days, {bool editing = false}) {
  final parts = value.split('[');
  final day = DateTime.tryParse(parts.first);
  if (day == null) return value;
  final date = days.format(day);
  if (parts.length == 1) return date;
  return '$date ${clockText(value, editing: editing)}';
}

String clockText(String value, {bool editing = false}) {
  final parts = value.split('[');
  final zone = parts.last.replaceAll(']', '');
  final clock = formatClock(DateTime.parse('${parts.first}Z'));
  final different =
      zone != deviceZone() && localMinute(value: value) != parts.first;
  final place = editing
      ? ' [$zone]'
      : different
      ? ' ${zonePlace(zone)}'
      : '';
  return '$clock$place';
}

String? dateInput(
  String typed,
  String locale, {
  String? held,
  DateTime? move,
}) => typedDate(
  region: regionOf(NumberFormat.decimalPattern(locale), locale),
  text: typed,
  held: held,
  moved: move == null ? null : storedDays.format(move),
);

BridgeCell dateValue(String? stored) =>
    stored == null ? emptyValue : textValue(.date, stored);

BridgeCell? typedValue(
  BridgeField field,
  String typed,
  NumberFormat numbers,
  String days, {
  String? held,
}) {
  final trimmed = typed.trim();
  if (trimmed.isEmpty) return emptyValue;
  switch (field.kind) {
    case .number:
      final number = readNumber(field.format, numbers, trimmed).number;
      return number == null ? null : numberValue(number);
    case .date:
      final stored = dateInput(trimmed, days, held: held);
      return stored == null ? null : dateValue(stored);
    default:
      return textValue(.text, typed);
  }
}

bool fits(BridgeField field, BridgeCell? value) => switch (value?.kind) {
  _ when field.kind == .formula => true,
  null || .empty => true,
  .text => field.kind.valueKind == .text || field.kind == .id,
  .number => field.kind == .number || field.kind == .id,
  .date => field.kind.valueKind == .date,
  .checkbox => field.kind == .checkbox,
  .select || .options => field.kind == .select,
  .links => field.kind == .link,
  .files => field.kind == .file,
  .agent || .id => false,
};

String misfit(FieldKind kind, String typed) =>
    '“$typed” is not a ${kind == .date ? 'date' : 'number'}.';
