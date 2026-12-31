part of 'automation_editor.dart';

bool _holdsSeveral(BridgeField field) => field.several && field.kind == .select;

BridgeStepCell _firstCell(
  BridgeField field, [
  BridgeCellChange change = .set_,
]) => BridgeStepCell(field: field.id, change: change);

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
