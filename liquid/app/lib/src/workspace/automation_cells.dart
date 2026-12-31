part of 'automation_editor.dart';

bool _holdsSeveral(BridgeField field) => field.several && field.kind == .select;

BridgeCell? _firstValue(BridgeField field) => switch (field.kind.valueKind) {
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

BridgeStepCell _firstCell(BridgeField field) => field.kind == .link
    ? BridgeStepCell(field: field.id, fromRow: true)
    : BridgeStepCell(field: field.id, value: _firstValue(field) ?? emptyValue);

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
