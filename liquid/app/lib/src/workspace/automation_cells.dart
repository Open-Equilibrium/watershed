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
  ('contains any of', BridgeMatch.anyOf, null),
  ('contains all of', BridgeMatch.allOf, null),
  ('contains none of', BridgeMatch.noneOf, null),
  ('is empty', BridgeMatch.empty, null),
  ('is not empty', BridgeMatch.notEmpty, null),
];

bool _holdsSeveral(BridgeField field) =>
    field.several && field.kind == BridgeFieldKind.select;

List<_Test> _tests(BridgeFieldKind kind) => switch (kind) {
  BridgeFieldKind.text => const [
    ('is', BridgeMatch.is_, null),
    ('is not', BridgeMatch.isNot, null),
    ('contains', BridgeMatch.contains, null),
    ('is empty', BridgeMatch.empty, null),
    ('is not empty', BridgeMatch.notEmpty, null),
  ],
  BridgeFieldKind.number => const [
    ('is', BridgeMatch.is_, null),
    ('is not', BridgeMatch.isNot, null),
    ('is more than', BridgeMatch.above, null),
    ('is less than', BridgeMatch.below, null),
    ('is empty', BridgeMatch.empty, null),
    ('is not empty', BridgeMatch.notEmpty, null),
  ],
  BridgeFieldKind.date => const [
    ('is', BridgeMatch.is_, null),
    ('is before', BridgeMatch.below, null),
    ('is after', BridgeMatch.above, null),
    ('is empty', BridgeMatch.empty, null),
    ('is not empty', BridgeMatch.notEmpty, null),
  ],
  BridgeFieldKind.select => const [
    ('is', BridgeMatch.is_, null),
    ('is not', BridgeMatch.isNot, null),
    ('is empty', BridgeMatch.empty, null),
    ('is not empty', BridgeMatch.notEmpty, null),
  ],
  BridgeFieldKind.checkbox => const [
    ('is checked', BridgeMatch.is_, true),
    ('is not checked', BridgeMatch.is_, false),
  ],
  _ => const [
    ('is empty', BridgeMatch.empty, null),
    ('is not empty', BridgeMatch.notEmpty, null),
  ],
};

BridgeCell? _firstValue(BridgeField field) => switch (field.kind) {
  BridgeFieldKind.number => numberValue(0),
  BridgeFieldKind.date => textValue(
    BridgeCellKind.date,
    storedDays.format(DateTime.now()),
  ),
  BridgeFieldKind.select => switch (field.options.firstOrNull) {
    final option? when field.several => optionsValue([option.id]),
    final option? => textValue(BridgeCellKind.select, option.id),
    null => null,
  },
  _ => textValue(BridgeCellKind.text, ''),
};

BridgeFilter _firstCondition(BridgeField field) =>
    field.kind == BridgeFieldKind.checkbox
    ? BridgeFilter(
        field: field.id,
        matches: BridgeMatch.is_,
        value: checkedValue(true),
      )
    : BridgeFilter(field: field.id, matches: BridgeMatch.notEmpty);

bool _needsValue(BridgeMatch match) => switch (match) {
  BridgeMatch.empty || BridgeMatch.notEmpty || BridgeMatch.between => false,
  _ => true,
};

bool _conditionable(BridgeField field) => field.kind != BridgeFieldKind.button;

bool _copyable(BridgeFieldKind kind) =>
    kind != BridgeFieldKind.select && _settable.contains(kind);

Iterable<BridgeField> _copyableOf(BridgeDatabase? target) =>
    target?.fields.where((field) => _copyable(field.kind)) ?? const [];

BridgeStepCell _firstCell(BridgeField field) =>
    BridgeStepCell(field: field.id, value: _firstValue(field) ?? emptyValue);

BridgeField? _comparable(BridgeField? field, BridgeComputed? last) =>
    field == null || field.kind != BridgeFieldKind.formula
    ? field
    : BridgeField(
        id: field.id,
        name: field.name,
        kind: switch (last?.kind) {
          BridgeValueKind.text => BridgeFieldKind.text,
          BridgeValueKind.bool => BridgeFieldKind.checkbox,
          _ => BridgeFieldKind.number,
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
          .where(
            (known) =>
                known.name == match[1] && known.kind != BridgeFieldKind.button,
          )
          .firstOrNull;
      return field == null ? match[0]! : '{${field.id}}';
    });
