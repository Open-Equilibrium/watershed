part of 'automation_editor.dart';

BridgeStep _copied(
  BridgeStep step, {
  List<BridgeFilter>? onlyIf,
  List<BridgeFilter>? filters,
  List<BridgeStepCell>? cells,
}) => BridgeStep(
  kind: step.kind,
  field: step.field,
  value: step.value,
  remove: step.remove,
  table: step.table,
  cells: cells ?? step.cells,
  message: step.message,
  template: step.template,
  area: step.area,
  parent: step.parent,
  row: step.row,
  assign: step.assign,
  fill: step.fill,
  onlyIf: onlyIf ?? step.onlyIf,
  filters: filters ?? step.filters,
);

extension _OnlyIfEditing on _AutomationEditorState {
  _Edit<BridgeStep> _editWholeStep(int index) {
    final of = _setup.steps.length;
    return (change) => _write(
      (now) => _with(now, steps: changed(now.steps, of, index, change)),
    );
  }

  Future<void> Function(ConditionsEdit) _editConditions(
    int index,
    BridgeStep opened,
    BridgeStep Function(BridgeStep now, ConditionsEdit change) edit,
  ) {
    BridgeStep rest(BridgeStep step) => edit(step, (_) => const []);
    return (change) => _write((now) {
      final held = now.steps.elementAtOrNull(index);
      if (held == null || !sameContent(rest(held), rest(opened))) return now;
      return _with(now, steps: [...now.steps]..[index] = edit(held, change));
    });
  }

  Widget _onlyIfLines(int index, BridgeStep step) => _conditions(
    key: _onlyIf.putIfAbsent(index, GlobalKey.new),
    table: _table,
    keyword: 'only if',
    conditions: step.onlyIf,
    edit: _editConditions(index, step, (now, change) {
      return _copied(now, onlyIf: change(now.onlyIf));
    }),
    frame: _Within.new,
    quiet: true,
  );
}
