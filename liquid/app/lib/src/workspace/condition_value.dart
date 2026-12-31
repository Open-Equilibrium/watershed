part of 'condition_editor.dart';

const _unfinished = 'Finish or remove this condition first.';

const _anyResult = <BridgeMatch>[
  .above,
  .below,
  .is_,
  .isNot,
  .contains,
  .empty,
  .notEmpty,
];

bool _asksValue(BridgeFilter test) =>
    test.matches == .moving ||
    needsValue(test.matches) && test.value?.kind != .checkbox;

String _hint(BridgeField? field, BridgeFilter condition) =>
    switch ((condition.matches, field?.kind)) {
      (.moving, _) => 'a time',
      (.between, _) => 'a day and a day',
      (_, .number || .id || .formula) => 'a number',
      (_, .date) => 'a day',
      (_, .select) => 'an option',
      (_, .link) => 'a row',
      _ => 'text',
    };

extension _ConditionValue on ConditionsState {
  ({List<BridgeFilter> tests, List<String> names, int at}) _testsOf(
    BridgeField field, {
    bool fresh = false,
  }) {
    BridgeFilter test(BridgeMatch matches, [BridgeCell? value]) =>
        BridgeFilter(field: field.id, matches: matches, value: value);
    final kind = _kindOf(field);
    final tests = [
      if (kind == .link && widget.offersThisRow(field)) test(.thisRow),
      if (kind == .checkbox) ...[
        test(.is_, checkedValue(true)),
        test(.is_, checkedValue(false)),
      ] else
        for (final matches in switch (kind) {
          .formula => _anyResult,
          .select || .link when field.several => severalMatches,
          _ => kind.rules.tests,
        })
          test(matches),
    ];
    final names = [
      for (final said in conditionsSaid(
        field: field,
        conditions: tests,
        rule: false,
      ))
        said.test,
    ];
    final now = _draft?.now;
    if (fresh || now == null) return (tests: tests, names: names, at: 0);
    final said = _asked(now).test;
    final at = now.matches == .moving
        ? tests.indexWhere((test) => test.matches == .moving)
        : names.indexOf(said);
    return at >= 0
        ? (tests: tests, names: names, at: at)
        : (tests: [...tests, now], names: [...names, said], at: tests.length);
  }

  FieldKind? _typesIn(BridgeField field, BridgeMatch matches) =>
      switch ((_kindOf(field), matches)) {
        (_, .empty || .notEmpty || .thisRow || .moving) => null,
        (.select || .link || .checkbox || .file, _) => null,
        (_, .contains) => .text,
        (.formula, .above || .below) => .number,
        (final kind, _) => kind,
      };

  BridgeFilter _carried(BridgeField field, BridgeFilter was, BridgeFilter to) {
    final several = matchesSeveral(to.matches);
    final held = heldValues(was.value);
    BridgeFilter test(BridgeCell? value) => BridgeFilter(
      field: was.field,
      matches: to.matches,
      value: value,
      until: to.matches == .between ? was.until : null,
      moving: to.matches == .moving ? was.moving : null,
    );
    if (to.value != null || !needsValue(to.matches)) return test(to.value);
    final carried = switch (field.kind) {
      .select when several => held.isEmpty ? null : optionsValue(held),
      .select => held.length == 1 ? textValue(.select, held.single) : null,
      _ => was.value,
    };
    final whole = BridgeFilter(
      field: was.field,
      matches: to.matches == .between ? .is_ : to.matches,
      value: carried,
    );
    return test(carried != null && _inForce(whole) ? carried : null);
  }

  String _boxText(BridgeCell? cell) {
    final field = _field;
    final text = cell?.text ?? '';
    final bare = field?.kind == .id && _draft?.now?.matches != .contains;
    return switch (cell?.kind) {
      .number when field?.kind == .id => '${cell!.number.toInt()}',
      .number => fieldNumberText(
        field?.format,
        _numbers,
        cell!.number,
        exact: true,
        bare: true,
      ),
      .date => shownDay(text, _locale),
      .text when bare && text.startsWith('${field!.prefix}-') => text.substring(
        field.prefix.length + 1,
      ),
      .text => text,
      _ => '',
    };
  }

  void _typedIn({required bool last}) {
    final draft = _draft!;
    draft
      ..within ??= (format: _field?.format, numbers: _numbers, locale: _locale)
      ..typed.add(last)
      ..last = last
      ..warned = false;
    if (!draft.lost) draft.problem = null;
  }

  bool _read() {
    final draft = _draft!;
    final (field, now, within) = (_field, draft.now, draft.within);
    if (draft.typed.isEmpty) return true;
    final kind = field == null || now == null
        ? null
        : _typesIn(field, now.matches);
    if (within == null || kind == null) return true;
    draft.problem = null;
    BridgeCell? box(BridgeCell? held, {required bool last}) {
      final text = (last ? _until : _from).text;
      final blank = kind == .text ? text.isEmpty : text.trim().isEmpty;
      if (draft.problem != null || blank || !draft.typed.contains(last)) {
        return held;
      }
      final (value, problem) = _readBox(field!, kind, text, within);
      if (problem != null) {
        draft
          ..problem = problem
          ..last = last;
      }
      return value;
    }

    var value = box(now!.value, last: false);
    var until = box(dayOrNull(now.until), last: true)?.text;
    if (draft.problem != null) return false;
    if (value?.text case final from? when (until ?? from).compareTo(from) < 0) {
      (value, until) = (textValue(.date, until!), from);
    }
    draft
      ..within = null
      ..typed.clear()
      ..now = BridgeFilter(
        field: now.field,
        matches: now.matches,
        value: value,
        until: now.matches == .between ? until : null,
      );
    return true;
  }

  (BridgeCell?, String?) _readBox(
    BridgeField field,
    FieldKind kind,
    String text,
    ({BridgeNumberFormat? format, NumberFormat numbers, String locale}) within,
  ) {
    final typed = text.trim();
    switch (kind) {
      case .number || .formula:
        final read = readNumber(within.format, within.numbers, typed);
        if (read.tooPrecise) {
          return (null, '“$typed” has more digits than Liquid keeps exactly.');
        }
        if (read.number case final number?) return (numberValue(number), null);
        if (kind == .formula) return (textValue(.text, text), null);
      case .date:
        if (parseDay(typed, within.locale) case final day?) {
          return (dateValue(storedDays.format(day)), null);
        }
      case .id:
        final value = textValue(.text, typed);
        final asked = BridgeFilter(
          field: field.id,
          matches: .is_,
          value: value,
        );
        return _inForce(asked)
            ? (value, null)
            : (null, '“$typed” is no ID of this Table.');
      default:
        return (textValue(.text, text), null);
    }
    return (null, misfit(kind == .date ? .date : .number, typed));
  }

  Widget _editor() {
    final field = _field;
    if (_draft!.part == .field || field == null) return _fields();
    final tests = _tests(field);
    final value = _value(field);
    final divider = BorderSide(color: context.ws.border);
    if (narrowWindow(context)) {
      return Column(
        mainAxisSize: .min,
        crossAxisAlignment: .stretch,
        children: [
          Container(
            decoration: BoxDecoration(border: Border(bottom: divider)),
            child: tests,
          ),
          value,
        ],
      );
    }
    return Stack(
      children: [
        Row(
          crossAxisAlignment: .start,
          children: [
            SizedBox(width: 168, child: tests),
            Expanded(child: value),
          ],
        ),
        PositionedDirectional(
          start: 168,
          top: 0,
          bottom: 0,
          child: ColoredBox(
            color: divider.color,
            child: const SizedBox(width: 1),
          ),
        ),
      ],
    );
  }

  Widget _fields() {
    final now = _draft?.now;
    return Column(
      mainAxisSize: .min,
      crossAxisAlignment: .stretch,
      children: [
        if (now != null && _field == null)
          _problemLine('This field was removed. Choose another one.'),
        _searched(
          'search',
          hint: 'Find a field',
          find: (typed) => Found([
            for (final field in widget.offered)
              if (holdsWords(field.name, searchWords(typed)))
                MenuRow(
                  key: Key('condition field ${field.name}'),
                  icon: field.shown.icon,
                  label: field.name,
                  checked: field.id == now?.field,
                  onTap: () => _pickField(field),
                ),
          ]),
        ),
      ],
    );
  }

  Widget _searched(
    String node, {
    required String hint,
    String? empty,
    required Found Function(String typed) find,
  }) => ConstrainedBox(
    constraints: const BoxConstraints(maxHeight: 300),
    child: SearchMenu(
      searchKey: Key('condition $node'),
      focus: _node(node),
      hint: hint,
      empty: empty,
      find: find,
    ),
  );

  Widget _list(String node, List<MenuEntry> entries) => Menu(
    key: ValueKey('$node ${_field?.id}'),
    focus: _node(node),
    framed: false,
    fromChecked: true,
    tall: touchFirst,
    entries: entries,
  );

  Widget _tests(BridgeField field) {
    final (:tests, :names, :at) = _testsOf(field);
    return Semantics(
      container: true,
      explicitChildNodes: true,
      label: 'Test',
      child: _list('test', [
        for (final (index, test) in tests.indexed)
          MenuRow(
            key: Key('condition test ${names[index]}'),
            label: names[index],
            checked: index == at,
            onTap: () => _pickTest(test),
          ),
      ]),
    );
  }

  Widget _value(BridgeField field) {
    final ws = context.ws;
    final draft = _draft!;
    final now = draft.now!;
    final kind = _typesIn(field, now.matches);
    final content = switch (now.matches) {
      .moving => _times(field),
      final matches when !needsValue(matches) => [_note(field, now)],
      _ when kind != null => _boxes(field, now, kind),
      _ when field.kind == .link => [
        _searched(
          'row',
          hint: ['Find a row', ?_linked(field)].join(' in '),
          empty: 'No rows yet',
          find: (typed) => _rowsOf(field.link ?? '', typed),
        ),
      ],
      _ when field.kind == .select => [
        _list('choice', [
          for (final option in field.options)
            _choice(option.id, option.name, tag: OptionTag(option)),
        ]),
      ],
      _ => [_note(field, now)],
    };
    return Container(
      constraints: const BoxConstraints(maxHeight: 330),
      child: SingleChildScrollView(
        padding: .all(kind == null ? 0 : WsMetrics.space3),
        child: DefaultTextStyle.merge(
          style: uiStyle(ws.text),
          child: Column(
            mainAxisSize: .min,
            crossAxisAlignment: .stretch,
            children: [
              ...content,
              if (draft.problem case final problem?) _problemLine(problem),
              if (kind != null && draft.typed.isNotEmpty)
                Padding(
                  padding: const .only(top: WsMetrics.space2, left: 2),
                  child: Text(
                    'Not in force yet. ⏎ saves it.',
                    style: compactStyle(ws.warning),
                  ),
                ),
            ],
          ),
        ),
      ),
    );
  }

  Widget _note(BridgeField field, BridgeFilter now) {
    final said = _asked(now).test;
    final text = switch (said) {
      'is empty' => 'has no value',
      'is not empty' => 'has any value',
      'is not checked' => 'is not checked, or was never set',
      'is this row' => 'leads to the row ${widget.thisRow}',
      _ => said,
    };
    return Padding(
      padding: const .all(WsMetrics.space4),
      child: Text(
        '${field.name} $text.',
        style: compactStyle(context.ws.textMuted),
      ),
    );
  }

  List<Widget> _times(BridgeField field) {
    final said = conditionsSaid(
      field: field,
      conditions: [
        for (final moving in BridgeMovingDate.values)
          BridgeFilter(field: field.id, matches: .moving, moving: moving),
      ],
      rule: false,
    );
    return [
      _list('choice', [
        for (final moving in BridgeMovingDate.values)
          _choice(
            moving.name,
            toBeginningOfSentenceCase(said[moving.index].value.single.text),
          ),
      ]),
    ];
  }

  MenuRow _choice(String id, String label, {String? lead, Widget? tag}) {
    final now = _draft!.now!;
    final checked = now.matches == .moving
        ? now.moving?.name == id
        : heldValues(now.value).contains(id);
    void pick() => _pick(id);
    return tag == null
        ? MenuRow(lead: lead, label: label, checked: checked, onTap: pick)
        : .custom(
            label: label,
            checked: checked,
            onTap: pick,
            child: Align(alignment: .centerLeft, child: tag),
          );
  }

  String? _linked(BridgeField field) =>
      switch (widget.state.tables.value.byId(field.link)) {
        final table? => titled(table.name),
        null => null,
      };

  List<Widget> _boxes(BridgeField field, BridgeFilter now, FieldKind kind) {
    final between = now.matches == .between;
    final dated = kind == .date;
    final [before, after] = kind == .number || kind == .formula
        ? signsOf(field.format, _numbers)
        : [
            kind == .id && field.prefix.isNotEmpty ? '${field.prefix}-' : '',
            '',
          ];
    final hint = switch (kind) {
      .number || .formula => '0',
      .date => shownDays(_locale).format(.utc(DateTime.now().year, 12, 31)),
      .id => '12',
      _ => 'Text',
    };
    final draft = _draft!;
    Widget box({required bool last}) {
      final text = last ? _until : _from;
      return Focus(
        canRequestFocus: false,
        skipTraversal: true,
        onFocusChange: (focused) {
          if (focused && draft.last != last) _refresh(() => draft.last = last);
        },
        child: _input(
          last ? 'until' : 'value',
          text,
          label: !between
              ? field.name
              : '${field.name} ${last ? 'until' : 'from'}',
          hint: hint,
          before: before,
          after: after,
          wrong: draft.problem != null && !draft.lost && draft.last == last,
          onChanged: (_) => _refresh(() => _typedIn(last: last)),
          onStep: !dated
              ? null
              : (by) => _refresh(() {
                  _typedIn(last: last);
                  writeText(
                    text,
                    textAtEnd(steppedDay(text.text, by, _locale)),
                  );
                }),
          onEnter: () => _entered(between: between),
        ),
      );
    }

    return [
      box(last: false),
      if (between) ...[
        Padding(
          padding: const .all(2),
          child: Text('and', style: compactStyle(context.ws.textMuted)),
        ),
        box(last: true),
      ],
      if (dated)
        Padding(
          padding: const .only(top: WsMetrics.space3),
          child: MonthDays(
            locale: _locale,
            day: parseDay((draft.last ? _until : _from).text, _locale),
            from: between ? parseDay(_from.text, _locale) : null,
            until: between ? parseDay(_until.text, _locale) : null,
            onDay: (day) {
              _typedIn(last: draft.last);
              writeText(
                draft.last ? _until : _from,
                textAtEnd(shownDays(_locale).format(day)),
              );
              _entered(between: between);
            },
          ),
        ),
    ];
  }

  void _entered({required bool between}) {
    final draft = _draft!..lost = false;
    final last = draft.last;
    if (!_keep()) return;
    if (between && (!last || draft.now!.value == null)) {
      _refresh(() => draft.last = !last);
      return _focus(last ? 'value' : 'until');
    }
    if (!draft.pending) return _done(.value);
    _refresh(() => draft.problem = _unfinished);
  }
}
