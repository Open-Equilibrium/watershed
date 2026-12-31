part of 'automation_editor.dart';

const _changes = <(String, BridgeCellChange)>[
  ('set to', .set_),
  ('add', .add),
  ('remove', .remove),
];

extension _ChangeRowsEditing on _AutomationEditorState {
  _Edit<BridgeFilter> _editFilter(int index, int of, int at) {
    final edit = _editWholeStep(index);
    return (change) => edit(
      (now) => _copied(now!, filters: changed(now.filters, of, at, change)),
    );
  }

  Iterable<BridgeField> _filterable(BridgeDatabase? target) =>
      (target?.fields ?? const <BridgeField>[]).where(
        (known) => known.kind.rules.tested,
      );

  Iterable<BridgeField> _linksAlike(BridgeField field) => _fields(
    (known) =>
        known.kind == .link &&
        known.link != null &&
        known.link == field.link &&
        (field.several || !known.several),
  );

  bool _hasSource(BridgeField field) => switch (field.kind) {
    .link => _linksHere(field) || _linksAlike(field).isNotEmpty,
    .select => field.options.isNotEmpty,
    _ => false,
  };

  Iterable<BridgeCellChange> _changesOf(BridgeField field) =>
      field.several && _hasSource(field)
      ? BridgeCellChange.values
      : const [.set_];

  Iterable<BridgeCellChange> _openChanges(
    BridgeField field,
    List<BridgeStepCell> others,
  ) {
    final taken = {
      for (final cell in others)
        if (cell.field == field.id) cell.change,
    };
    return _changesOf(field).where(
      (change) => change == .set_
          ? taken.isEmpty
          : !taken.contains(change) && !taken.contains(BridgeCellChange.set_),
    );
  }

  BridgeStepCell _firstChange(BridgeField field, BridgeCellChange change) {
    if (field.kind != .link) {
      return BridgeStepCell(
        field: field.id,
        value: _firstValue(field) ?? emptyValue,
        change: change,
      );
    }
    final alike = _linksHere(field) ? null : _linksAlike(field).firstOrNull;
    return BridgeStepCell(
      field: field.id,
      value: !_linksHere(field) && alike == null ? emptyValue : null,
      from: alike?.id,
      fromRow: _linksHere(field),
      change: change,
    );
  }

  Widget _changeRows(
    int index,
    BridgeStep step,
    _Line Function(List<Widget>) line,
  ) {
    final target = _databases[step.table];
    final filters = step.filters.length;
    return Column(
      crossAxisAlignment: .start,
      children: [
        line([
          Text(filters == 0 ? 'change every row in' : 'change rows in'),
          _tableToken(
            'row table $index',
            step.table,
            (table) => _editStep(index)(
              (_) =>
                  BridgeStep(kind: .changeRows, table: table, cells: const []),
            ),
          ),
        ]),
        _Within([
          for (final (at, filter) in step.filters.indexed)
            _condition(
              filter,
              _editFilter(index, filters, at),
              keyword: at == 0 ? 'where' : 'and',
              at: '$index where $at',
              table: step.table,
            ),
          _Line(
            keyword: filters == 0 ? 'where' : 'and',
            children: [
              Token(
                name: 'add where $index',
                label: 'condition',
                add: true,
                choices: _fieldChoices(
                  _filterable(target),
                  null,
                  (field) => _editFilter(index, filters, filters)(
                    (_) => _linksHere(field)
                        ? BridgeFilter(field: field.id, matches: .thisRow)
                        : _firstCondition(field),
                  ),
                ),
              ),
            ],
          ),
          for (var at = 0; at < step.cells.length; at++)
            _changeLine(index, at, step, target),
          _Line(
            keyword: step.cells.isEmpty ? 'with' : 'and',
            children: [_addChange(index, step, target)],
          ),
        ]),
      ],
    );
  }

  Iterable<BridgeField> _changeable(
    BridgeDatabase? target,
    List<BridgeStepCell> others,
  ) => (target?.fields ?? const <BridgeField>[]).where(
    (field) =>
        (field.kind == .link || field.kind.rules.set) &&
        _openChanges(field, others).isNotEmpty,
  );

  Token _addChange(int index, BridgeStep step, BridgeDatabase? target) => Token(
    name: 'add cell $index',
    label: 'change',
    add: true,
    choices: _fieldChoices(
      _changeable(target, step.cells),
      null,
      (field) => _editCell(index, step, step.cells.length)(
        (_) => _firstChange(field, _openChanges(field, step.cells).first),
      ),
    ),
  );

  Widget _changeLine(
    int index,
    int at,
    BridgeStep step,
    BridgeDatabase? target,
  ) {
    final cell = step.cells[at];
    final edit = _editCell(index, step, at);
    void set(BridgeStepCell next) => edit((_) => next);
    final others = [
      for (final (other, cell) in step.cells.indexed)
        if (other != at) cell,
    ];
    final field = target?.fields.byId(cell.field);
    final open = field == null
        ? const <BridgeCellChange>[]
        : _openChanges(field, others);
    void source({String? from, bool fromRow = false, BridgeCell? value}) => set(
      BridgeStepCell(
        field: cell.field,
        value: value,
        from: from,
        fromRow: fromRow,
        change: cell.change,
      ),
    );
    final name = 'cell source $index $at';
    final sourced = cell.from != null || cell.fromRow;
    final linking = field?.kind == .link;
    final linked = cell.value?.links.length ?? 0;
    final alike = field == null
        ? const <BridgeField>[]
        : linking
        ? _linksAlike(field)
        : _fields(
            (known) => known.kind == field.kind && known.kind.rules.copied,
          );
    final sources = <Choice>[
      if (field != null) ...[
        if (!linking)
          ('a value', !sourced, () => set(_firstChange(field, cell.change)))
        else if (cell.change == .set_)
          ('empty', !sourced, () => source(value: emptyValue)),
        if (_linksHere(field))
          ('this row', cell.fromRow, () => source(fromRow: true)),
        ..._fieldChoices(alike, cell.from, (known) => source(from: known.id)),
      ],
    ];
    return _Line(
      keyword: at == 0 ? 'with' : 'and',
      onRemove: () => edit(null),
      removeKey: 'remove cell $index $at',
      children: [
        _fieldToken(
          'cell field $index $at',
          cell.field,
          field,
          _fieldChoices(
            _changeable(target, others),
            cell.field,
            (known) =>
                set(_firstChange(known, _openChanges(known, others).first)),
          ),
          fits:
              field == null ||
              _fits(field, cell.value) &&
                  (cell.change == .set_ ||
                      field.several && (linking || field.kind == .select)),
        ),
        if (open.length < 2 && cell.change == .set_)
          const Text('set to')
        else
          Token(
            name: 'cell change $index $at',
            label: _changes.firstWhere((known) => known.$2 == cell.change).$1,
            choices: [
              for (final (label, change) in _changes)
                if (open.contains(change))
                  (
                    label,
                    change == cell.change,
                    () => set(
                      cell.value?.kind == .empty || !sourced && linking
                          ? _firstChange(field!, change)
                          : BridgeStepCell(
                              field: cell.field,
                              value: cell.value,
                              from: cell.from,
                              fromRow: cell.fromRow,
                              change: change,
                            ),
                    ),
                  ),
            ],
          ),
        if (cell.fromRow)
          Token(
            name: name,
            label: 'this row',
            reference: true,
            danger: !_linksHere(field),
            choices: sources,
          )
        else if (linking || sources.length > 1 || cell.from != null)
          _fieldToken(
            name,
            cell.from,
            _fieldOf(cell.from),
            sources,
            fits: field == null || alike.any((known) => known.id == cell.from),
            unset: !linking
                ? 'a value'
                : linked == 0
                ? 'empty'
                : plural(linked, 'row'),
          ),
        if (!sourced && field != null && !linking)
          _changedValue(
            index,
            at,
            field,
            cell,
            (value) => source(value: value),
          ),
      ],
    );
  }

  Widget _changedValue(
    int index,
    int at,
    BridgeField field,
    BridgeStepCell cell,
    ValueChanged<BridgeCell> set,
  ) {
    final key = 'cell value $index $at';
    if (cell.change == .set_) {
      return _value(key, field, cell.value, set, clear: true);
    }
    return _values(key, field, cell.value, 'an option', (value) {
      if (value.kind != .empty) set(value);
    });
  }
}
