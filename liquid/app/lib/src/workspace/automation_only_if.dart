part of 'automation_editor.dart';

BridgeStep _onlyIf(BridgeStep step, List<BridgeFilter> onlyIf) => BridgeStep(
  kind: step.kind,
  field: step.field,
  value: step.value,
  remove: step.remove,
  table: step.table,
  cells: step.cells,
  message: step.message,
  template: step.template,
  area: step.area,
  parent: step.parent,
  row: step.row,
  assign: step.assign,
  fill: step.fill,
  onlyIf: onlyIf,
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
    return (change) =>
        edit((now) => _onlyIf(now!, changed(now.onlyIf, of, at, change)));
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
    return Padding(
      padding: const .only(left: _Line.keywordWidth),
      child: Column(
        crossAxisAlignment: .stretch,
        spacing: WsMetrics.space2,
        children: [
          for (final (at, condition) in step.onlyIf.indexed)
            _condition(
              condition,
              _editOnlyIf(index, of, at),
              keyword: at == 0 ? 'only if' : 'and',
              at: '$index $at',
            ),
          _Line(keyword: 'and', children: [_addOnlyIf(index, of, 'condition')]),
        ],
      ),
    );
  }
}
