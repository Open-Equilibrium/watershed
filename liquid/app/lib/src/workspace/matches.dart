import 'package:intl/intl.dart';

import '../rust/api/database.dart';
import 'cell_values.dart';
import 'lookup.dart';
import 'table_cells.dart' show numberText;

const severalMatches = <BridgeMatch>[
  .anyOf,
  .allOf,
  .noneOf,
  .empty,
  .notEmpty,
];

List<BridgeMatch> matchesOf(BridgeField field) => switch (field.kind) {
  .text => const [.is_, .isNot, .contains, .empty, .notEmpty],
  .number ||
  .formula => const [.is_, .isNot, .above, .below, .empty, .notEmpty],
  .date => const [.is_, .moving, .below, .above, .between, .empty, .notEmpty],
  .select when field.several => severalMatches,
  .select => const [.is_, .isNot, .empty, .notEmpty],
  .id => const [.is_, .contains],
  .file => const [.empty, .notEmpty],
  _ => const [.is_, .empty, .notEmpty],
};

String matchLabel(BridgeMatch match, BridgeFieldKind? kind) => switch (match) {
  .moving => 'is in',
  .above when kind == .date => 'is after',
  .below when kind == .date => 'is before',
  .contains => 'contains',
  .is_ => 'is',
  .empty => 'is empty',
  .notEmpty => 'is not empty',
  .between => 'is between',
  .isNot => 'is not',
  .above => 'is more than',
  .below => 'is less than',
  .thisRow => 'is this row',
  .anyOf => 'contains any of',
  .allOf => 'contains all of',
  .noneOf => 'contains none of',
};

String tickedLabel({required bool ticked}) => ticked ? 'ticked' : 'not ticked';

String shownDay(String? stored, DateFormat days) =>
    switch (DateTime.tryParse(stored ?? '')) {
      final day? => days.format(day),
      null => stored ?? '',
    };

String comparedText(
  BridgeField field,
  BridgeCell? value,
  NumberFormat numbers,
  DateFormat days,
) => switch (value?.kind) {
  .number when field.kind == .id && field.prefix.isNotEmpty =>
    '${field.prefix}-${value!.number.toInt()}',
  .number => numberText(numbers, value!.number),
  .date => shownDay(value!.text, days),
  .text => value!.text ?? '',
  _ => '',
};

String? filterLabel(
  BridgeFilter filter,
  List<BridgeField> fields,
  NumberFormat numbers,
  DateFormat days,
) {
  final field = fields.byId(filter.field);
  if (field == null) return null;
  final value = filter.value;
  final match = matchOf(field, filter.matches);
  final said = '${field.name} ${matchLabel(match, field.kind)}';
  return switch (match) {
    .empty || .notEmpty || .thisRow => said,
    .moving => '${field.name}: ${movingDateName(filter.moving!).toLowerCase()}',
    .between =>
      '$said ${shownDay(value?.text, days)} and '
          '${shownDay(filter.until, days)}',
    _ when value?.kind == .checkbox =>
      '${field.name} is '
          '${tickedLabel(ticked: value!.checked == (match == .is_))}',
    _ when value?.kind == .select || matchesSeveral(match) =>
      '$said ${[for (final id in heldValues(value)) field.options.byId(id)?.name ?? 'a removed option'].join(', ')}',
    _ => '$said ${comparedText(field, value, numbers, days)}',
  };
}
