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

  _Edit<BridgeFilter> _editOnlyIf(int index, int of, int at) {
    final edit = _editWholeStep(index);
    return (change) => edit(
      (now) => _copied(now!, onlyIf: changed(now.onlyIf, of, at, change)),
    );
  }

  Widget _addOnlyIf(int index, int of, String label) => Token(
    name: 'only if $index',
    label: label,
    add: true,
    choices: _fieldChoices(
      _fields(_conditionable),
      null,
      (field) => _editOnlyIf(index, of, of)((_) => _firstCondition(field)),
    ),
  );

  Widget _onlyIfLines(int index, BridgeStep step) {
    final of = step.onlyIf.length;
    return _Within([
      for (final (at, condition) in step.onlyIf.indexed)
        _condition(
          condition,
          _editOnlyIf(index, of, at),
          keyword: at == 0 ? 'only if' : 'and',
          at: '$index $at',
        ),
      _Line(keyword: 'and', children: [_addOnlyIf(index, of, 'condition')]),
    ]);
  }
}
