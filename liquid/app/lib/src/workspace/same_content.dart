import '../rust/api/automation.dart';
import '../rust/api/database.dart';

bool sameContent(Object? a, Object? b) {
  final (left, right) = (_parts(a), _parts(b));
  if (left == null || right == null) return a == b;
  return left.length == right.length &&
      left.indexed.every((part) => sameContent(part.$2, right[part.$1]));
}

List<Object?>? _parts(Object? of) => switch (of) {
  final List<Object?> items => items,
  BridgeAutomationSetup() => [of.name, of.trigger, of.conditions, of.steps],
  BridgeStep() => [
    (of.kind, of.field, of.table, of.message),
    (of.template, of.area, of.parent, of.row),
    of.value,
    of.remove,
    of.cells,
  ],
  BridgeStepCell() => [of.field, of.value, of.from],
  BridgeTab() => [
    (of.id, of.name, of.layout, of.group, of.groupUnit, of.date, of.week),
    of.cards,
    of.sorts,
    of.filters,
    if (of.group != null) of.folded,
  ],
  BridgeFilter() => [of.field, of.matches, of.value, of.until],
  BridgeCell() => [
    (of.kind, of.text, of.number, of.checked),
    of.files,
    of.links,
    of.options,
  ],
  _ => null,
};
