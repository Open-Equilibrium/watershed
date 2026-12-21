part of 'automation_editor.dart';

extension _SentenceEditing on _AutomationEditorState {
  void _setTrigger({BridgeTriggerKind? kind, String? table, String? field}) {
    _update(() {
      if (kind != null && kind != _kind) {
        _kind = kind;
        _field = null;
      }
      if (table != null && table != _table) {
        _table = table;
        _field = null;
        _need(table);
      }
      if (field != null) _field = field;
    });
    final trigger = switch ((_kind, _table, _field)) {
      (BridgeTriggerKind.rowAdded, final table?, _) => BridgeTrigger(
        kind: BridgeTriggerKind.rowAdded,
        table: table,
      ),
      (final kind?, final table?, final field?) => BridgeTrigger(
        kind: kind,
        table: table,
        field: field,
      ),
      _ => null,
    };
    if (trigger == null) return;
    final left = _setup.trigger?.table;
    final moved = left != trigger.table;
    _write(
      trigger: trigger,
      conditions: moved ? const [] : null,
      steps: moved
          ? [
              for (final step in _setup.steps)
                if (step.kind != BridgeStepKind.set_)
                  BridgeStep(
                    kind: step.kind,
                    table: step.table,
                    template: step.template,
                    area: step.area,
                    parent: step.parent,
                    cells: [
                      for (final cell in step.cells)
                        if (cell.from == null) cell,
                    ],
                    message: step.kind == BridgeStepKind.notify
                        ? shownMessage(step.message ?? '', _databases[left])
                        : null,
                  ),
            ]
          : null,
    );
  }

  List<BridgePage> _pagesIn(String? area) =>
      area == null ? const [] : _state.pages(area).value;

  Iterable<BridgeField> _fields(bool Function(BridgeField) keep) =>
      (_database?.fields ?? const <BridgeField>[]).where(keep);

  BridgeField? _fieldOf(String? id) => _database?.fields.byId(id);

  void _setCondition(int index, BridgeFilter condition) =>
      _write(conditions: [..._setup.conditions]..[index] = condition);

  void _setStep(int index, BridgeStep step) =>
      _write(steps: [..._setup.steps]..[index] = step);

  List<Choice> _choices<T>(
    Iterable<T> from,
    (String name, String id) Function(T) of,
    String? chosen,
    ValueChanged<T> pick,
  ) => [
    for (final known in from)
      if (of(known) case (final name, final id))
        (name, id == chosen, () => pick(known)),
  ];

  List<Choice> _fieldChoices(
    Iterable<BridgeField> from,
    String? chosen,
    ValueChanged<BridgeField> pick,
  ) => _choices(from, (field) => (field.name, field.id), chosen, pick);

  Token _tableToken(
    String name,
    String? table,
    ValueChanged<String> pick, {
    bool reference = true,
  }) => Token(
    name: name,
    label: table == null ? 'a Table' : tableName(_state, table),
    reference: reference,
    danger: table != null && _state.tables.value.byId(table) == null,
    choices: _choices(
      _state.tables.value,
      (known) => (titled(known.name), known.id),
      table,
      (known) => pick(known.id),
    ),
  );

  Token _fieldToken(
    String name,
    String? id,
    BridgeField? field,
    List<Choice> choices, {
    String? unset,
  }) {
    final set = id != null || unset == null;
    return Token(
      name: name,
      label: field?.name ?? (set ? 'a removed field' : unset),
      reference: set,
      danger: set && field == null,
      choices: choices,
    );
  }

  Widget _when() {
    final clicked = _kind == BridgeTriggerKind.clicked;
    final table = _tableToken(
      'table',
      _table,
      (table) => _setTrigger(table: table),
      reference: _table != null,
    );
    return _Line(
      keyword: 'When',
      children: [
        Token(
          name: 'when',
          label: switch (_kind) {
            null => 'choose when',
            BridgeTriggerKind.rowAdded => 'a row is added',
            BridgeTriggerKind.fieldChanged => 'the field',
            BridgeTriggerKind.clicked => 'the button',
          },
          choices: [
            for (final (label, choice) in const [
              ('a row is added', BridgeTriggerKind.rowAdded),
              ('a field changes', BridgeTriggerKind.fieldChanged),
              ('a button is clicked', BridgeTriggerKind.clicked),
            ])
              (label, choice == _kind, () => _setTrigger(kind: choice)),
          ],
        ),
        if (_kind == BridgeTriggerKind.rowAdded) ...[
          const Text('to'),
          table,
        ] else if (_kind != null) ...[
          _fieldToken(
            'field',
            _field,
            _fieldOf(_field),
            _fieldChoices(
              _fields(
                (known) => clicked
                    ? known.kind == BridgeFieldKind.button
                    : _conditionable(known),
              ),
              _field,
              (known) => _setTrigger(field: known.id),
            ),
            unset: clicked ? 'a button' : 'a field',
          ),
          const Text('in'),
          table,
          Text(clicked ? 'is clicked' : 'changes'),
        ],
      ],
    );
  }

  Widget _condition(int index, BridgeFilter condition) {
    final field = _fieldOf(condition.field);
    final comparable = _comparable(field, _lastResults[condition.field]);
    final tests = _tests(comparable?.kind ?? BridgeFieldKind.file);
    final shown =
        tests
            .where(
              (test) =>
                  test.$2 == condition.matches &&
                  (test.$3 == null || test.$3 == condition.value?.checked),
            )
            .firstOrNull
            ?.$1 ??
        'is';
    void set(BridgeMatch matches, BridgeCell? value) => _setCondition(
      index,
      BridgeFilter(field: condition.field, matches: matches, value: value),
    );
    return _Line(
      keyword: index == 0 ? 'If' : 'and',
      onRemove: () =>
          _write(conditions: [..._setup.conditions]..removeAt(index)),
      removeKey: 'remove condition $index',
      children: [
        _fieldToken(
          'condition field $index',
          condition.field,
          field,
          _fieldChoices(
            _fields(_conditionable),
            condition.field,
            (known) => _setCondition(
              index,
              _firstCondition(
                _comparable(known, _lastResults[known.id]) ?? known,
              ),
            ),
          ),
        ),
        Token(
          name: 'test $index',
          label: shown,
          choices: [
            for (final (label, match, checked) in tests)
              (
                label,
                label == shown,
                () {
                  final value = checked != null
                      ? checkedValue(checked)
                      : !_needsValue(match) || comparable == null
                      ? null
                      : condition.value != null &&
                            _needsValue(condition.matches)
                      ? condition.value
                      : match == BridgeMatch.contains
                      ? textValue(BridgeCellKind.text, '')
                      : _firstValue(comparable);
                  if (_needsValue(match) && value == null) return;
                  set(match, value);
                },
              ),
          ],
        ),
        if (_needsValue(condition.matches) &&
            comparable?.kind != BridgeFieldKind.checkbox)
          _value(
            'value $index',
            condition.matches == BridgeMatch.contains
                ? BridgeField(
                    id: condition.field,
                    name: '',
                    kind: BridgeFieldKind.text,
                    options: const [],
                    formula: '',
                  )
                : comparable,
            condition.value,
            (value) => set(condition.matches, value),
          ),
      ],
    );
  }

  Widget _cellLine(
    int index,
    List<BridgeStepCell> cells,
    int at,
    BridgeDatabase? target,
    ValueChanged<List<BridgeStepCell>> setCells,
  ) {
    final cell = cells[at];
    void set(BridgeStepCell next) => setCells([...cells]..[at] = next);
    final field = target?.fields.byId(cell.field);
    return _Line(
      keyword: at == 0 ? 'with' : 'and',
      onRemove: () => setCells([...cells]..removeAt(at)),
      removeKey: 'remove cell $index $at',
      children: [
        _fieldToken(
          'cell field $index $at',
          cell.field,
          field,
          _fieldChoices(
            _copyableOf(target),
            cell.field,
            (known) => set(_firstCell(known)),
          ),
        ),
        const Text('set to'),
        _fieldToken('cell source $index $at', cell.from, _fieldOf(cell.from), [
          if (field != null) ...[
            ('a value', cell.from == null, () => set(_firstCell(field))),
            ..._fieldChoices(
              _fields(
                (known) => known.kind == field.kind && _copyable(known.kind),
              ),
              cell.from,
              (known) => set(BridgeStepCell(field: cell.field, from: known.id)),
            ),
          ],
        ], unset: 'a value'),
        if (cell.from == null && field != null)
          _value(
            'cell value $index $at',
            field,
            cell.value,
            (value) => set(BridgeStepCell(field: cell.field, value: value)),
          ),
      ],
    );
  }

  Widget _step(int index, BridgeStep step) {
    _Line line(List<Widget> children) => _Line(
      keyword: index == 0 ? 'Then' : 'and',
      onRemove: () => _write(steps: [..._setup.steps]..removeAt(index)),
      removeKey: 'remove step $index',
      children: children,
    );
    switch (step.kind) {
      case BridgeStepKind.set_:
        void set(String? field, BridgeCell value) => _setStep(
          index,
          BridgeStep(
            kind: BridgeStepKind.set_,
            field: field,
            value: value,
            cells: const [],
          ),
        );
        final field = _fieldOf(step.field);
        return line([
          const Text('set'),
          _fieldToken(
            'set field $index',
            step.field,
            field,
            _fieldChoices(
              _fields((known) => _settable.contains(known.kind)),
              step.field,
              (known) => set(known.id, emptyValue),
            ),
          ),
          const Text('to'),
          _value(
            'set value $index',
            field,
            step.value,
            (value) => set(step.field, value),
            clear: true,
          ),
        ]);
      case BridgeStepKind.addRow:
        final target = _databases[step.table];
        void set(String? table, List<BridgeStepCell> cells) => _setStep(
          index,
          BridgeStep(kind: BridgeStepKind.addRow, table: table, cells: cells),
        );
        void setCells(List<BridgeStepCell> cells) => set(step.table, cells);
        return Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            line([
              const Text('add a row to'),
              _tableToken(
                'row table $index',
                step.table,
                (table) => set(table, const []),
              ),
            ]),
            for (final (at, _) in step.cells.indexed)
              _cellLine(index, step.cells, at, target, setCells),
            _Line(
              keyword: step.cells.isEmpty ? 'with' : 'and',
              children: [
                Token(
                  name: 'add cell $index',
                  label: 'cell',
                  add: true,
                  choices: _fieldChoices(
                    _copyableOf(target),
                    null,
                    (known) => setCells([...step.cells, _firstCell(known)]),
                  ),
                ),
              ],
            ),
          ],
        );
      case BridgeStepKind.createPage:
        final chosen = _state.templates
            .where((known) => known.$2.id == step.template)
            .firstOrNull;
        final area = _state.areas.value.byId(step.area);
        final parent = _pagesIn(step.area).byId(step.parent);
        final title = _fieldOf(step.field);
        void set(
          String? template,
          String? area,
          String? parent,
          String? title,
        ) => _setStep(
          index,
          BridgeStep(
            kind: BridgeStepKind.createPage,
            template: template,
            area: area,
            parent: parent,
            field: title,
            cells: const [],
          ),
        );
        void under(String? parent) =>
            set(step.template, step.area, parent, step.field);
        void titledBy(String? title) =>
            set(step.template, step.area, step.parent, title);
        return line([
          const Text('create a Page from'),
          Token(
            name: 'page template $index',
            label: chosen?.$2.title ?? 'a template',
            reference: true,
            danger: step.template != null && chosen == null,
            choices: _choices(
              _state.templates,
              (known) => (titled(known.$2.title), known.$2.id),
              step.template,
              (known) => set(
                known.$2.id,
                step.area ?? known.$1,
                step.parent,
                step.field,
              ),
            ),
          ),
          const Text('in'),
          Token(
            name: 'page area $index',
            label: area?.name ?? 'an area',
            reference: true,
            danger: step.area != null && area == null,
            choices: _choices(
              _state.areas.value,
              (known) => (titled(known.name), known.id),
              step.area,
              (known) => set(step.template, known.id, null, step.field),
            ),
          ),
          const Text('under'),
          Token(
            name: 'page parent $index',
            label: parent?.title ?? 'no Page',
            reference: true,
            choices: [
              ('no Page', step.parent == null, () => under(null)),
              ..._choices(
                _pagesIn(step.area).where((known) => !known.template),
                (known) => (titled(known.title), known.id),
                step.parent,
                (known) => under(known.id),
              ),
            ],
          ),
          const Text('titled'),
          Token(
            name: 'page title $index',
            label: title?.name ?? "the template's title",
            reference: title != null,
            danger: step.field != null && title == null,
            choices: [
              (
                "the template's title",
                step.field == null,
                () => titledBy(null),
              ),
              ..._fieldChoices(
                _fields((known) => known.kind == BridgeFieldKind.text),
                step.field,
                (known) => titledBy(known.id),
              ),
            ],
          ),
        ]);
      case BridgeStepKind.notify:
        return line([
          Icon(LucideIcons.bell, size: 14, color: context.ws.textMuted),
          const Text('show a notification'),
          _typedValue(
            'message $index',
            shownMessage(step.message ?? '', _database),
            'Message; {Field} shows its value',
            (typed) {
              final stored = storedMessage(typed, _database);
              if (stored == step.message) return;
              _setStep(
                index,
                BridgeStep(
                  kind: BridgeStepKind.notify,
                  cells: const [],
                  message: stored,
                ),
              );
            },
            width: 320,
          ),
        ]);
    }
  }
}
