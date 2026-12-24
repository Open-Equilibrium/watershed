import '../rust/api/automation.dart';
import '../rust/api/chart.dart';
import '../rust/api/comment.dart';
import '../rust/api/database.dart';
import '../rust/api/markdown.dart' show BridgePasted;
import '../rust/api/section.dart' show BridgeParagraph, BridgeRun;
import '../rust/api/session.dart' show BridgeModelChoice;

bool sameContent(Object? a, Object? b) {
  final (left, right) = (_parts(a), _parts(b));
  if (left == null || right == null) return a == b;
  return left.length == right.length &&
      left.indexed.every((part) => sameContent(part.$2, right[part.$1]));
}

List<Object?>? _parts(Object? of) => switch (of) {
  final List<Object?> items => items,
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
  ],
  BridgeFill() => [(of.instruction, of.like, of.unsure), of.read, of.fill],
  BridgeAssign() => [(of.host, of.hostName, of.agent, of.task), of.thread],
  BridgeNewThread() => [
    (of.root, of.project, of.permissions, of.role, of.area, of.askAccess),
    of.model,
  ],
  BridgeModelChoice() => [
    (of.instance, of.model),
    of.optionIds,
    of.values,
    of.toggleIds,
  ],
  BridgeKnownAgents() => [(of.host, of.hostName), of.agents],
  BridgeStepCell() => [of.field, of.value, of.from, of.fromRow],
  BridgeTab() => [
    (of.id, of.name, of.layout, of.group, of.groupUnit, of.date, of.week),
    of.cards,
    of.sorts,
    of.filters,
    if (of.group != null || of.layout == .board) of.folded,
    of.subGroup,
    if (of.subGroup != null) of.subFolded,
    of.limits,
  ],
  BridgeChartSetup() => [
    (of.kind, of.table, of.page, of.block, of.source),
    (of.group, of.value, of.field, of.unit),
    (of.from, of.to, of.overTime, of.even),
    of.filters,
  ],
  BridgeGroupLimit() => [of.field, of.value, of.rows],
  BridgeFilter() => [of.field, of.matches, of.value, of.until],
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
  BridgeParagraph() => [(of.id, of.style, of.indent), of.runs],
  BridgeRun() => [of.text, of.marks],
  _ => null,
};
