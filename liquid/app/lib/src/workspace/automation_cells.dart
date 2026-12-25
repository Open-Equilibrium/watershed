part of 'automation_editor.dart';

typedef _Test = (String label, BridgeMatch match, bool? checked);

const _settable = {
  BridgeFieldKind.text,
  BridgeFieldKind.number,
  BridgeFieldKind.select,
  BridgeFieldKind.date,
  BridgeFieldKind.checkbox,
};

bool _holdsSeveral(BridgeField field) => field.several && field.kind == .select;

List<_Test> _testsOf(BridgeField? field, BridgeMatch shown) => [
  if (!matchesSeveral(shown) && field?.kind == .checkbox)
    for (final ticked in const [true, false])
      ('is ${tickedLabel(ticked: ticked)}', .is_, ticked)
  else
    for (final match
        in matchesSeveral(shown)
            ? severalMatches
            : field != null && _settable.contains(field.kind)
            ? matchesOf(field)
            : const <BridgeMatch>[.empty, .notEmpty])
      (matchLabel(match, field?.kind), match, null),
];

BridgeCell? _firstValue(BridgeField field) => switch (field.kind) {
  .number => numberValue(0),
  .date => textValue(.date, storedDays.format(.now())),
  .select => switch (field.options.firstOrNull) {
    final option? when field.several => optionsValue([option.id]),
    final option? => textValue(.select, option.id),
    null => null,
  },
  .checkbox => checkedValue(false),
  _ => textValue(.text, ''),
};

bool _fits(BridgeField field, BridgeCell? value) => switch (value?.kind) {
  _ when field.kind == .formula => true,
  null || .empty => true,
  .text => field.kind == .text,
  .number => field.kind == .number,
  .date => field.kind == .date,
  .checkbox => field.kind == .checkbox,
  .select || .options => field.kind == .select,
  .links => field.kind == .link,
  .files => field.kind == .file,
  .agent || .id => false,
};

BridgeFilter _firstCondition(BridgeField field) => field.kind == .checkbox
    ? BridgeFilter(field: field.id, matches: .is_, value: checkedValue(true))
    : BridgeFilter(field: field.id, matches: .notEmpty);

bool _needsValue(BridgeMatch match) => switch (match) {
  .empty || .notEmpty || .moving || .thisRow => false,
  _ => true,
};

bool _conditionable(BridgeField field) =>
    field.kind != .button && field.kind != .agent && field.kind != .id;

bool _copyable(BridgeFieldKind kind) =>
    kind != .select && _settable.contains(kind);

BridgeStepCell _firstCell(BridgeField field) => field.kind == .link
    ? BridgeStepCell(field: field.id, fromRow: true)
    : BridgeStepCell(field: field.id, value: _firstValue(field) ?? emptyValue);

BridgeField? _comparable(BridgeField? field, BridgeComputed? last) =>
    field == null || field.kind != .formula
    ? field
    : BridgeField(
        id: field.id,
        name: field.name,
        kind: switch (last?.kind) {
          .text => .text,
          .bool => .checkbox,
          _ => .number,
        },
        options: const [],
        formula: field.formula,
      );

final _braced = RegExp(r'\{([^{}]+)\}');

String shownMessage(String stored, BridgeDatabase? database) =>
    stored.replaceAllMapped(_braced, (match) {
      final field = database?.fields.byId(match[1]);
      return field == null ? match[0]! : '{${field.name}}';
    });

String storedMessage(String shown, BridgeDatabase? database) =>
    shown.replaceAllMapped(_braced, (match) {
      final field = database?.fields
          .where((known) => known.name == match[1] && known.kind != .button)
          .firstOrNull;
      return field == null ? match[0]! : '{${field.id}}';
    });
