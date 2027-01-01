part of 'automation_editor.dart';

typedef _Edit<T> = void Function(T Function(T? now)? change);

extension _SentenceEditing on _AutomationEditorState {
  void _setTrigger({BridgeTriggerKind? kind, String? table, String? field}) {
    _update(() {
      if (kind != null && kind != _kind) {
        _kind = kind;
        _minute = null;
        _repeat = null;
        _onDay = null;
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
        repeat: _repeat != null && _onDay != null ? (_repeat!, _onDay!) : null,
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
    _choosingTrigger = trigger == null;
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

  Iterable<BridgeField> get _watched => _fields(
    (known) =>
        known.kind != .id &&
        !known.kind.fromHistory &&
        known.kind.rules.tests.isNotEmpty,
  );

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

  bool _noRow(BridgeStep step) =>
      _kind == BridgeTriggerKind.timeComes &&
      step.kind == BridgeStepKind.notify &&
      _braced
          .allMatches(step.message ?? '')
          .any((match) => _database?.fields.byId(match[1]) != null);

  String get _finishEdit => switch (_kind) {
    _ when _table == null => 'Choose a Table.',
    .clicked when _field == null => 'Choose a button.',
    .fieldChanged || .dateComes when _field == null => 'Choose a field.',
    .timeComes when _repeat == null => 'Choose when to repeat.',
    .timeComes when _onDay == null => 'Choose a day.',
    .timeComes || .dateComes when _minute == null => 'Enter a time.',
    _ => 'Finish this edit to save it.',
  };

  Widget _clockToken() {
    final locale = daysIn(context);
    final stored = _minute == null
        ? ''
        : formatClock(DateTime(2000, 1, 1, 0, _minute!));
    return _typedValue('time', stored, '09:00', (typed) {
      if (typed == stored) return;
      final time = dateInput(typed, locale);
      if (time == null || !time.contains('T')) {
        writeText(_texts['time']!, textAtEnd(stored));
        return _state.report('“$typed” is not a time. Try 07:30.');
      }
      final at = DateTime.parse("${time.split('[').first}Z");
      _minute = at.hour * 60 + at.minute;
      _setTrigger();
    }, width: 90);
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
            label: _repeat?.name ?? 'Choose when',
            choices: [
              for (final cycle in BridgeRepeat.values)
                (
                  cycle.name,
                  cycle == _repeat,
                  () {
                    _repeat = cycle;
                    _onDay = cycle == .weekly || cycle == .monthly ? null : 1;
                    _setTrigger();
                  },
                ),
            ],
          ),
          if (_repeat == .weekly || _repeat == .monthly)
            Token(
              name: 'on day',
              label: _onDay == null ? 'Choose a day' : label(_onDay!),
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
              dated || clicked
                  ? _fields(
                      (known) =>
                          known.kind ==
                          (dated ? FieldKind.date : FieldKind.button),
                    )
                  : _watched,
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

  Widget _conditions({
    Key? key,
    required String? table,
    required String keyword,
    required List<BridgeFilter> conditions,
    required Future<void> Function(ConditionsEdit change) edit,
    required Widget Function(List<Widget> lines) frame,
    bool quiet = false,
    bool where = false,
  }) {
    final fields = _databases[table]?.fields;
    if (fields == null) return const SizedBox.shrink();
    return Conditions(
      key: key,
      state: _state,
      table: table,
      known: fields,
      offered: [
        for (final field in fields)
          if (field.kind.rules.tests.isNotEmpty) field,
      ],
      conditions: conditions,
      offersThisRow: (field) => where && _linksHere(field),
      thisRow: 'that started this Automation',
      onEdit: edit,
      look: ConditionLines(
        keyword: keyword,
        asked: _asked,
        quiet: quiet,
        frame: frame,
        line: (keyword, child) => _Line(keyword: keyword, children: [child]),
      ),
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
          (
            'this row',
            cell.fromRow,
            () => set(BridgeStepCell(field: field.id, fromRow: true)),
          ),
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
            unset: field?.kind == .link ? 'Choose a source' : 'a value',
          ),
        if (cell.from == null &&
            !cell.fromRow &&
            field != null &&
            field.kind != .link)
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
      _editStep(index)(
        (_) => BridgeStep(kind: .set_, field: field.id, cells: const []),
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
        if (step.onlyIf.isEmpty)
          Token(
            name: 'only if $index',
            label: 'only if',
            add: true,
            onTap: () => _onlyIf[index]?.currentState?.start(),
          ),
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
              _fields(
                (field) => _holdsSeveral(field) && field.options.isNotEmpty,
              ),
              step.field,
              (known) => edit(
                (_) =>
                    BridgeStep(kind: .change, field: known.id, cells: const []),
              ),
            ),
            unset: 'Choose a field',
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
            label: chosen?.title ?? 'Choose a template',
            reference: true,
            danger: step.template != null && chosen == null,
            choices: _choices(
              templates,
              (known) => (titled(known.title), known.id),
              step.template,
              (known) => set(
                template: known.id,
                area:
                    step.area ??
                    (step.row ? known.area ?? _state.shownArea : null),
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
              if (_kind != .timeComes)
                (
                  'This row',
                  step.row,
                  () => set(row: true, area: step.area ?? _state.shownArea),
                ),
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
            _kind == .timeComes
                ? 'Message'
                : 'Message; {Field} shows its value',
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
          if (_noRow(step))
            Text(
              'A repeating time has no row to read. Remove the field.',
              style: smallStyle(context.ws.danger),
            ),
        ]);
    }
  }
}
