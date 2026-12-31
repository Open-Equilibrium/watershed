part of 'automation_editor.dart';

typedef _Edit<T> = void Function(T Function(T? now)? change);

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
      (.timeComes, final table?, _) => BridgeTrigger(
        kind: .timeComes,
        table: table,
        minute: _minute,
        repeat: (_repeat, _onDay),
      ),
      (.dateComes, final table?, final field?) => BridgeTrigger(
        kind: .dateComes,
        table: table,
        field: field,
        minute: _minute,
      ),
      (.rowAdded, final table?, _) => BridgeTrigger(
        kind: .rowAdded,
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
    _stored = trigger;
    final fields = _databases[left];
    _write(
      (now) => _with(
        now,
        trigger: trigger,
        conditions: moved ? const [] : null,
        steps: moved
            ? [
                for (final step in now.steps)
                  if (step.kind != .set_ &&
                      step.kind != .change &&
                      step.kind != .fill &&
                      !step.filters.any((filter) => filter.matches == .thisRow))
                    BridgeStep(
                      assign: _moved(step.assign, fields),
                      kind: step.kind,
                      table: step.table,
                      template: step.template,
                      area: step.area,
                      parent: step.parent,
                      row: step.row,
                      cells: [
                        for (final cell in step.cells)
                          if (cell.from == null && !cell.fromRow) cell,
                      ],
                      filters: step.filters,
                      message: step.kind == .notify
                          ? shownMessage(step.message ?? '', fields)
                          : null,
                    ),
              ]
            : null,
      ),
    );
  }

  BridgeAssign? _moved(BridgeAssign? assign, BridgeDatabase? fields) =>
      assign == null
      ? null
      : BridgeAssign(
          host: assign.host,
          hostName: assign.hostName,
          agent: assign.agent,
          thread: assign.thread,
          task: shownMessage(assign.task, fields),
        );

  List<BridgePage> _pagesIn(String? area) =>
      area == null ? const [] : _state.pages(area).value;

  Iterable<BridgeField> _fields(bool Function(BridgeField) keep) =>
      (_database?.fields ?? const <BridgeField>[]).where(keep);

  Iterable<BridgeField> get _asked =>
      _fields((known) => known.kind.rules.tested);

  bool _linksHere(BridgeField? field) =>
      field?.kind == .link && field?.link == _table;

  Iterable<BridgeField> _fillable(BridgeDatabase? target) =>
      (target?.fields ?? const <BridgeField>[]).where(
        (field) => field.kind.rules.copied || _linksHere(field),
      );

  BridgeField? _fieldOf(String? id) => _database?.fields.byId(id);

  BridgeAutomationSetup _with(
    BridgeAutomationSetup now, {
    String? name,
    BridgeTrigger? trigger,
    List<BridgeFilter>? conditions,
    List<BridgeStep>? steps,
    bool? outside,
  }) {
    final kept = steps ?? now.steps;
    return BridgeAutomationSetup(
      name: name ?? now.name,
      trigger: trigger ?? now.trigger,
      conditions: conditions ?? now.conditions,
      steps: kept,
      outside: (outside ?? now.outside) && mayPassOutside(kept),
    );
  }

  _Edit<BridgeFilter> _editCondition(int index) {
    final of = _setup.conditions.length;
    return (change) => _write(
      (now) =>
          _with(now, conditions: changed(now.conditions, of, index, change)),
    );
  }

  _Edit<BridgeStep> _editStep(int index) {
    final edit = _editWholeStep(index);
    return (change) => edit(
      change == null
          ? null
          : (now) => _copied(change(now), onlyIf: now?.onlyIf ?? const []),
    );
  }

  _Edit<BridgeStepCell> _editCell(int index, BridgeStep step, int at) {
    final edit = _editStep(index);
    return (change) => edit(
      (now) => _copied(
        now!,
        cells: changed(now.cells, step.cells.length, at, change),
      ),
    );
  }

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
  }) {
    final tables = _state.tables.value.where(
      (known) => known.template == _automation?.template,
    );
    return Token(
      name: name,
      label: table == null ? 'a Table' : tableName(_state, table),
      reference: reference,
      danger: table != null && _state.tables.value.byId(table) == null,
      choices: _choices(
        tables,
        (known) => (titled(known.name), known.id),
        table,
        (known) => pick(known.id),
      ),
      means: tables.map(_state.tablePath).toList(),
    );
  }

  Token _fieldToken(
    String name,
    String? id,
    BridgeField? field,
    List<Choice> choices, {
    String? unset,
    bool fits = true,
  }) {
    final set = id != null || unset == null;
    return Token(
      name: name,
      label: field?.name ?? (set ? 'a removed field' : unset),
      reference: set,
      danger: set && (field == null || !fits),
      choices: choices,
    );
  }

  Widget _clockToken() {
    return _typedValue(
      'time',
      formatClock(DateTime(2000, 1, 1, _minute ~/ 60, _minute % 60)),
      '09:00',
      (typed) {
        final time = dateInput(typed, 'en_US');
        if (time == null || !time.contains('T')) return;
        final at = DateTime.parse("${time.split('[').first}Z");
        _minute = at.hour * 60 + at.minute;
        _setTrigger();
      },
      width: 90,
    );
  }

  Widget _when() {
    final dated = _kind == .dateComes;
    final days = DateFormat.EEEE(Localizations.localeOf(context).toString())
        .dateSymbols
        .WEEKDAYS;
    String label(int day) => _repeat == .weekly ? days[day % 7] : '$day';
    final clicked = _kind == .clicked;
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
            .rowAdded => 'a row is added',
            .fieldChanged => 'the field',
            .clicked => 'the button',
            .dateComes => 'a date comes',
            .timeComes => 'a time comes',
          },
          choices: [
            for (final (label, choice) in const [
              ('a row is added', BridgeTriggerKind.rowAdded),
              ('a field changes', BridgeTriggerKind.fieldChanged),
              ('a button is clicked', BridgeTriggerKind.clicked),
              ('a date comes', BridgeTriggerKind.dateComes),
              ('a time comes', BridgeTriggerKind.timeComes),
            ])
              (label, choice == _kind, () => _setTrigger(kind: choice)),
          ],
        ),
        if (_kind == .rowAdded) ...[
          const Text('to'),
          table,
        ] else if (_kind == .timeComes) ...[
          Token(
            name: 'repeat',
            label: _repeat.name,
            choices: [
              for (final cycle in BridgeRepeat.values)
                (
                  cycle.name,
                  cycle == _repeat,
                  () {
                    _repeat = cycle;
                    _onDay = 1;
                    _setTrigger();
                  },
                ),
            ],
          ),
          if (_repeat == .weekly || _repeat == .monthly)
            Token(
              name: 'on day',
              label: label(_onDay),
              choices: [
                for (int i = 1; i <= (_repeat == .weekly ? 7 : 31); i++)
                  (
                    label(i),
                    _onDay == i,
                    () {
                      _onDay = i;
                      _setTrigger();
                    },
                  ),
              ],
            ),
          const Text('at'),
          _clockToken(),
          const Text('in'),
          table,
        ] else if (_kind != null) ...[
          _fieldToken(
            'field',
            _field,
            _fieldOf(_field),
            _fieldChoices(
              _fields(
                (known) =>
                    known.kind == .date ||
                    !dated &&
                        (clicked
                            ? known.kind == .button
                            : known.kind.rules.tested),
              ),
              _field,
              (known) => _setTrigger(field: known.id),
            ),
            unset: clicked ? 'a button' : 'a field',
          ),
          const Text('in'),
          table,
          if (dated) ...[
            const Text('at that time and without one at'),
            _clockToken(),
          ] else
            Text(clicked ? 'is clicked' : 'changes'),
        ],
      ],
    );
  }

  Widget _condition(
    BridgeFilter condition,
    _Edit<BridgeFilter> edit, {
    required String keyword,
    required String at,
    String? table,
  }) {
    final fields = table == null ? _asked : _filterable(_databases[table]);
    final results = table == null
        ? _lastResults
        : _formulaLast[table] ?? const {};
    final field = fields
        .where((known) => known.id == condition.field)
        .firstOrNull;
    final here = table != null && _linksHere(field);
    final comparable = _comparable(field, results[condition.field]);
    final matches = comparable == null
        ? condition.matches
        : matchOf(comparable, condition.matches);
    final several = matchesSeveral(matches);
    final kind = comparable?.kind ?? .file;
    final tests = _tests(
      kind,
      several || (comparable != null && _holdsSeveral(comparable))
          ? severalMatches
          : [if (here || matches == .thisRow) .thisRow, ...kind.rules.tests],
    );
    final shown =
        tests
            .where(
              (test) =>
                  test.$2 == matches &&
                  (test.$3 == null || test.$3 == condition.value?.checked),
            )
            .firstOrNull
            ?.$1 ??
        'is';
    void set(BridgeMatch matches, BridgeCell? value) => edit(
      (now) => BridgeFilter(
        field: now!.field,
        matches: matches,
        value: value,
        until: matches == .between ? now.until ?? value?.text : null,
        moving: matches == .moving ? now.moving ?? .nextSevenDays : null,
      ),
    );
    return _Line(
      keyword: keyword,
      onRemove: () => edit(null),
      removeKey: 'remove condition $at',
      children: [
        _fieldToken(
          'condition field $at',
          condition.field,
          field,
          _fieldChoices(
            fields,
            condition.field,
            (known) => edit(
              (_) => table != null && _linksHere(known)
                  ? BridgeFilter(field: known.id, matches: .thisRow)
                  : _firstCondition(
                      _comparable(known, results[known.id]) ?? known,
                    ),
            ),
          ),
          fits: field == null || _fits(field, condition.value),
        ),
        Token(
          name: 'test $at',
          label: shown,
          danger: matches == .thisRow && !here,
          choices: [
            for (final (label, match, checked) in tests)
              (
                label,
                label == shown,
                () {
                  final value = checked != null
                      ? checkedValue(checked)
                      : !needsValue(match) || comparable == null
                      ? null
                      : condition.value != null && needsValue(condition.matches)
                      ? matchesSeveral(match)
                            ? optionsValue(heldValues(condition.value))
                            : condition.value
                      : match == .contains
                      ? textValue(.text, '')
                      : _firstValue(comparable);
                  if (needsValue(match) && value == null) return;
                  set(match, value);
                },
              ),
          ],
        ),
        if (several && comparable != null)
          _values('value $at', comparable, condition.value, 'an option', (
            value,
          ) {
            if (value.kind != .empty) set(matches, value);
          })
        else if (needsValue(condition.matches) && comparable?.kind != .checkbox)
          _value(
            'value $at',
            condition.matches == .contains
                ? BridgeField(
                    id: condition.field,
                    name: '',
                    kind: .text,
                    options: const [],
                    formula: '',
                  )
                : comparable,
            condition.value,
            (value) => edit(
              (now) => BridgeFilter(
                field: now!.field,
                matches: now.matches,
                value: value,
                until: now.until,
              ),
            ),
          ),
        if (matches == .between) ...[
          const Text('and'),
          _value(
            'until $at',
            comparable,
            textValue(.date, condition.until ?? ''),
            (until) => edit(
              (now) => BridgeFilter(
                field: now!.field,
                matches: now.matches,
                value: now.value,
                until: until.text,
              ),
            ),
          ),
        ],
        if (condition.moving case final moving?)
          Token(
            name: 'value $at',
            label: movingDateName(moving).toLowerCase(),
            choices: [
              for (final each in BridgeMovingDate.values)
                (
                  movingDateName(each).toLowerCase(),
                  each == moving,
                  () => edit((now) => movingFilter(now!.field, each)),
                ),
            ],
          ),
      ],
    );
  }

  Widget _cellLine(int index, int at, BridgeStep step, BridgeDatabase? target) {
    final cell = step.cells[at];
    final edit = _editCell(index, step, at);
    void set(BridgeStepCell next) => edit((_) => next);
    final field = target?.fields.byId(cell.field);
    final sources = [
      if (field != null) ...[
        if (field.kind != .link)
          ('a value', cell.from == null, () => set(_firstCell(field))),
        if (_linksHere(field))
          ('this row', cell.fromRow, () => set(_firstCell(field))),
        ..._fieldChoices(
          _fields(
            (known) => known.kind == field.kind && known.kind.rules.copied,
          ),
          cell.from,
          (known) => set(BridgeStepCell(field: cell.field, from: known.id)),
        ),
      ],
    ];
    final source = 'cell source $index $at';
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
            _fillable(target),
            cell.field,
            (known) => set(_firstCell(known)),
          ),
        ),
        const Text('set to'),
        if (cell.fromRow)
          Token(
            name: source,
            label: 'this row',
            reference: true,
            danger: !_linksHere(field),
            choices: sources,
          )
        else
          _fieldToken(
            source,
            cell.from,
            _fieldOf(cell.from),
            sources,
            unset: 'a value',
          ),
        if (cell.from == null && !cell.fromRow && field != null)
          _value(
            'cell value $index $at',
            field,
            cell.value,
            (value) =>
                edit((now) => BridgeStepCell(field: now!.field, value: value)),
          ),
      ],
    );
  }

  Token _setField(int index, String? id) => _fieldToken(
    'set field $index',
    id,
    _fieldOf(id),
    _fieldChoices(_fields((known) => known.kind.rules.set), id, (field) {
      if (id == null) _update(() => _choosingField = false);
      _editStep(index)(
        (_) => BridgeStep(
          kind: .set_,
          field: field.id,
          value: emptyValue,
          cells: const [],
        ),
      );
    }),
    unset: 'Choose a field',
  );

  Widget _step(int index, BridgeStep step) {
    final edit = _editStep(index);
    _Line line(List<Widget> children) => _Line(
      keyword: index == 0 ? 'Then' : 'and',
      onRemove: () => edit(null),
      removeKey: 'remove step $index',
      children: [
        ...children,
        if (step.onlyIf.isEmpty) _addOnlyIf(index, 0, 'only if'),
      ],
    );
    switch (step.kind) {
      case .set_:
        final field = _fieldOf(step.field);
        return line([
          const Text('set'),
          _setField(index, step.field),
          const Text('to'),
          _value(
            'set value $index',
            field,
            step.value,
            (value) => edit(
              (now) => BridgeStep(
                kind: .set_,
                field: now!.field,
                value: value,
                cells: const [],
              ),
            ),
            clear: true,
          ),
        ]);
      case .change:
        final field = _fieldOf(step.field);
        void set(BridgeField? field, BridgeCell add, BridgeCell remove) {
          final values = [...heldValues(add), ...heldValues(remove)];
          if (field == null || values.isEmpty) return;
          edit(
            (_) => BridgeStep(
              kind: .change,
              field: field.id,
              value: add,
              remove: remove,
              cells: const [],
            ),
          );
        }
        BridgeCell without(BridgeCell? from, BridgeCell taken) => optionsValue([
          for (final option in heldValues(from))
            if (!heldValues(taken).contains(option)) option,
        ]);
        return line([
          const Text('in'),
          _fieldToken(
            'change field $index',
            step.field,
            field,
            _fieldChoices(
              _fields(_holdsSeveral),
              step.field,
              (known) =>
                  set(known, _firstValue(known) ?? emptyValue, emptyValue),
            ),
          ),
          if (field != null) ...[
            const Text('add'),
            _values(
              'add values $index',
              field,
              step.value,
              'nothing',
              (add) => set(field, add, without(step.remove, add)),
            ),
            const Text('and remove'),
            _values(
              'remove values $index',
              field,
              step.remove,
              'nothing',
              (remove) => set(field, without(step.value, remove), remove),
            ),
          ],
        ]);
      case .addRow:
        final target = _databases[step.table];
        return Column(
          crossAxisAlignment: .start,
          children: [
            line([
              const Text('add a row to'),
              _tableToken(
                'row table $index',
                step.table,
                (table) => edit(
                  (_) =>
                      BridgeStep(kind: .addRow, table: table, cells: const []),
                ),
              ),
            ]),
            _Within([
              for (var at = 0; at < step.cells.length; at++)
                _cellLine(index, at, step, target),
              _Line(
                keyword: step.cells.isEmpty ? 'with' : 'and',
                children: [
                  Token(
                    name: 'add cell $index',
                    label: 'cell',
                    add: true,
                    choices: _fieldChoices(
                      _fillable(target),
                      null,
                      (known) => _editCell(index, step, step.cells.length)(
                        (_) => _firstCell(known),
                      ),
                    ),
                  ),
                ],
              ),
            ]),
          ],
        );
      case .changeRows:
        return _changeRows(index, step, line);
      case .createPage:
        final templates = _state.templates.usableIn(_automation?.template);
        final chosen = templates.byId(step.template);
        final area = _state.areas.value.byId(step.area);
        final parent = _pagesIn(step.area).byId(step.parent);
        final title = _fieldOf(step.field);
        void set({
          String? template,
          String? area,
          (String?,)? parent,
          (String?,)? title,
          bool? row,
        }) => edit(
          (now) => BridgeStep(
            kind: .createPage,
            template: template ?? now!.template,
            area: area ?? now!.area,
            parent: parent == null ? now!.parent : parent.$1,
            field: title == null ? now!.field : title.$1,
            row: row ?? now!.row,
            cells: const [],
          ),
        );
        return line([
          const Text('create a Page from'),
          Token(
            name: 'page template $index',
            label: chosen?.title ?? 'a template',
            reference: true,
            danger: step.template != null && chosen == null,
            choices: _choices(
              templates,
              (known) => (titled(known.title), known.id),
              step.template,
              (known) => set(
                template: known.id,
                area: step.area ?? known.area ?? _state.shownArea,
              ),
            ),
          ),
          const Text('in'),
          Token(
            name: 'page area $index',
            label: step.row ? 'this row' : area?.name ?? 'an area',
            reference: true,
            danger: !step.row && step.area != null && area == null,
            choices: [
              ('This row', step.row, () => set(row: true)),
              ..._choices(
                _state.areas.value,
                (known) =>
                    ('A separate Page in ${titled(known.name)}', known.id),
                step.row ? null : step.area,
                (known) => set(area: known.id, parent: (null,), row: false),
              ),
            ],
          ),
          if (!step.row) ...[
            const Text('under'),
            Token(
              name: 'page parent $index',
              label: parent?.title ?? 'no Page',
              reference: true,
              choices: [
                ('no Page', step.parent == null, () => set(parent: (null,))),
                ..._choices(
                  _pagesIn(step.area).where((known) => !known.template),
                  (known) => (titled(known.title), known.id),
                  step.parent,
                  (known) => set(parent: (known.id,)),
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
                  () => set(title: (null,)),
                ),
                ..._fieldChoices(
                  _fields((known) => known.kind == .text),
                  step.field,
                  (known) => set(title: (known.id,)),
                ),
              ],
            ),
          ],
        ]);
      case .fill:
        return _fillLines(index, step.fill!, line);
      case .assign:
        return _assign(index, step, line);
      case .notify:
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
              edit(
                (_) =>
                    BridgeStep(kind: .notify, cells: const [], message: stored),
              );
            },
            width: 320,
          ),
        ]);
    }
  }
}
