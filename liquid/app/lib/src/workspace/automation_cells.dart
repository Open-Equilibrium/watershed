part of 'automation_editor.dart';

typedef _Test = (String label, BridgeMatch match, bool? checked);

const _settable = {
  BridgeFieldKind.text,
  BridgeFieldKind.number,
  BridgeFieldKind.select,
  BridgeFieldKind.date,
  BridgeFieldKind.checkbox,
};

const _severalTests = <_Test>[
  ('contains any of', .anyOf, null),
  ('contains all of', .allOf, null),
  ('contains none of', .noneOf, null),
  ('is empty', .empty, null),
  ('is not empty', .notEmpty, null),
];

const _Test _isThisRow = ('is this row', .thisRow, null);

bool _holdsSeveral(BridgeField field) => field.several && field.kind == .select;

List<_Test> _tests(BridgeFieldKind kind) => switch (kind) {
  .text => const [
    ('is', .is_, null),
    ('is not', .isNot, null),
    ('contains', .contains, null),
    ('is empty', .empty, null),
    ('is not empty', .notEmpty, null),
  ],
  .number => const [
    ('is', .is_, null),
    ('is not', .isNot, null),
    ('is more than', .above, null),
    ('is less than', .below, null),
    ('is empty', .empty, null),
    ('is not empty', .notEmpty, null),
  ],
  .date => const [
    ('is', .is_, null),
    ('is in', .moving, null),
    ('is before', .below, null),
    ('is after', .above, null),
    ('is between', .between, null),
    ('is empty', .empty, null),
    ('is not empty', .notEmpty, null),
  ],
  .select => const [
    ('is', .is_, null),
    ('is not', .isNot, null),
    ('is empty', .empty, null),
    ('is not empty', .notEmpty, null),
  ],
  .checkbox => const [
    ('is checked', .is_, true),
    ('is not checked', .is_, false),
  ],
  _ => const [('is empty', .empty, null), ('is not empty', .notEmpty, null)],
};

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
