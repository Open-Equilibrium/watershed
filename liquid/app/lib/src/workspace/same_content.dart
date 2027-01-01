import '../rust/api/automation.dart';
import '../rust/api/chart.dart';
import '../rust/api/comment.dart';
import '../rust/api/database.dart';
import '../rust/api/markdown.dart' show BridgePasted;
import '../rust/api/section.dart' show BridgeParagraph, BridgeRun;
import '../rust/api/session.dart' show BridgeModelChoice;
import '../rust/api/table_files.dart' show BridgeNamedRange;
import 'cell_values.dart' show groupKey;

bool sameContent(Object? a, Object? b) {
  final (left, right) = (_parts(a), _parts(b));
  if (left == null || right == null) return a == b;
  return left.length == right.length &&
      left.indexed.every((part) => sameContent(part.$2, right[part.$1]));
}

List<String> _keys(Iterable<(String, BridgeCell)> of) =>
    [for (final (key, value) in of) '$key ${groupKey(value)}']..sort();

List<Object?>? _parts(Object? of) => switch (of) {
  final List<Object?> items => items,
  BridgeNamedRange() => [
    of.names,
    of.range.rows,
    for (final table in of.range.tables) ...[table.table, table.fields],
  ],
  BridgeAutomationSetup() => [
    (of.name, of.trigger, of.outside),
    of.conditions,
    of.steps,
  ],
  BridgeStep() => [
    (of.kind, of.field, of.table, of.message),
    (of.template, of.area, of.parent, of.row),
    of.value,
    of.remove,
    of.cells,
    of.assign,
    of.fill,
    of.onlyIf,
    of.filters,
  ],
  BridgeFill() => [(of.instruction, of.like, of.unsure), of.read, of.fill],
  BridgeAssign() => [(of.host, of.hostName, of.agent, of.task), of.thread],
  BridgeNewThread() => [
    (of.root, of.project, of.role, of.area, of.askAccess, of.together),
    of.model,
  ],
  BridgeModelChoice() => [
    (of.instance, of.model),
    of.optionIds,
    of.values,
    of.toggleIds,
  ],
  BridgeKnownAgents() => [(of.host, of.hostName), of.agents],
  BridgeStepCell() => [of.field, of.value, of.from, of.fromRow, of.change],
  BridgeTab() => [
    (of.id, of.name, of.layout, of.group, of.groupUnit, of.date, of.week),
    of.cards,
    of.sorts,
    of.filters,
    if (of.group != null || of.layout == .board)
      _keys([for (final value in of.folded) ('', value)]),
    of.subGroup,
    if (of.subGroup != null)
      _keys([for (final value in of.subFolded) ('', value)]),
    _keys([
      for (final limit in of.limits)
        ('${limit.field} ${limit.rows}', limit.value),
    ]),
    [for (final chosen in of.emptyGroups) '${chosen.field} ${chosen.shown}']
      ..sort(),
    _keys([for (final group in of.hidden) (group.field, group.value)]),
  ],
  BridgeChartSetup() => [
    (of.kind, of.table, of.page, of.block, of.source),
    (of.group, of.value, of.field, of.unit),
    (of.from, of.to, of.overTime, of.even),
    of.filters,
  ],
  BridgeFilter() => [of.field, of.matches, of.value, of.until, of.moving],
  BridgeCell() => [
    (of.kind, of.text, of.number, of.checked, of.worker),
    of.files,
    of.links,
    of.options,
  ],
  BridgePasted() => [
    (of.kind, of.language, of.text, of.source, of.closed),
    of.paragraph,
  ],
  BridgeParagraph() => [(of.id, of.style, of.indent, of.callout), of.runs],
  BridgeRun() => [of.text, of.marks],
  _ => null,
};
