part of 'table_block.dart';

extension _TableBlockQuery on _TableBlockState {
  void _searched(String text) {
    _searchSettle?.cancel();
    _searchSettle = Timer(const Duration(milliseconds: 150), () {
      if (!mounted || text == _search) return;
      _update(() => _search = text);
      _toTop();
      unawaited(_rows.reread());
    });
  }

  void _sortBy(BridgeField field) {
    final sorts = _liveSorts;
    final only = sorts.length == 1 ? sorts.first : null;
    final next = switch (only) {
      final sort? when sort.field == field.id && !sort.descending => [
        BridgeSort(field: field.id, descending: true),
      ],
      final sort? when sort.field == field.id => const <BridgeSort>[],
      _ => [BridgeSort(field: field.id, descending: false)],
    };
    _setSorts((_) => next);
  }

  void _setSorts(List<BridgeSort> Function(List<BridgeSort> now) change) {
    _edit((now) => copiedTab(now, sorts: change(_live(now.sorts, _sortField))));
  }

  void _setSort(String field, bool? descending) => _setSorts(
    (now) => [
      for (final sort in now)
        if (sort.field != field)
          sort
        else if (descending != null)
          BridgeSort(field: field, descending: descending),
      if (descending != null && now.every((sort) => sort.field != field))
        BridgeSort(field: field, descending: descending),
    ],
  );

  void _setFilter(int of, int at, BridgeFilter? filter) => _edit(
    (now) => copiedTab(
      now,
      filters: changed(
        _live(now.filters, _filterField),
        of,
        at,
        filter == null ? null : (_) => filter,
      ),
    ),
  );

  void _setGroup(String? field) => _edit(
    (now) => copiedTab(
      now,
      group: (field,),
      subGroup: now.subGroup == field ? (null,) : null,
    ),
  );

  void _setSubGroup(String? field) =>
      _edit((now) => copiedTab(now, subGroup: (field,)));

  void _setCard(
    List<BridgeField> fields,
    Set<String> excluded,
    String? field,
    bool on,
  ) => _edit((now) {
    final shown = cardFieldsOf(now, fields, excluded);
    final cards = [
      for (final each in fields.besideTitle)
        if (each.id == field ? on : shown.contains(each)) each.id,
    ];
    return copiedTab(now, cards: (field == null ? null : cards,));
  });

  void _setWeek(bool week) => _edit((now) => copiedTab(now, week: week));

  void _setGroupUnit(BridgeGroupUnit unit) => _edit(
    (now) => unit == groupUnitOf(now) ? now : copiedTab(now, groupUnit: unit),
  );

  void _setEmptyGroups(String field, bool shown) =>
      _edit((now) => showingEmptyGroups(now, field, shown));

  void _setDate(String? field) =>
      _edit((now) => copiedTab(now, date: (field,)));

  bool _isField(String id) =>
      _database?.fields.any((field) => field.id == id) ?? false;

  String _sortField(BridgeSort sort) => sort.field;
  String _filterField(BridgeFilter filter) => filter.field;

  List<BridgeSort> get _liveSorts => _live(_tab.sorts, _sortField);
  List<BridgeFilter> get _liveFilters => _live(_tab.filters, _filterField);

  List<T> _live<T>(List<T> items, String Function(T) fieldOf) => [
    for (final item in items)
      if (_isField(fieldOf(item))) item,
  ];

  bool _hasEmptyGroups(BridgeField field) => switch (field.kind) {
    .link || .select || .checkbox => true,
    _ => false,
  };

  Widget _groupControl(BridgeDatabase database, [BridgeField? group]) {
    final calendar = _tab.layout == .calendar;
    final primary = group == null && !calendar;
    final (label, icon, chosen, set) = switch (group) {
      _? => (
        'Sub-group',
        LucideIcons.layoutList,
        _subGroupOf(database),
        _setSubGroup,
      ),
      null when calendar => (
        'Date',
        LucideIcons.calendar,
        _dateOf(database),
        _setDate,
      ),
      null => ('Group', LucideIcons.kanban, _groupOf(database), _setGroup),
    };
    final eligible = [
      for (final field in database.fields)
        if (calendar
            ? field.kind == .date
            : field.id != group?.id && groupable.contains(field.kind))
          field,
    ];
    return QueryAnchor(
      anchor: (toggle, _) => SetupControl(
        key: Key('table ${label.toLowerCase()}'),
        icon: icon,
        label: label,
        value: chosen?.name,
        onTap: toggle,
      ),
      menu: (close) => queryMenu([
        MenuHeading(calendar ? label : '$label by'),
        if (group != null || _tab.layout == .table)
          queryChoice(
            close,
            LucideIcons.x,
            'None',
            () => set(null),
            checked: chosen == null,
          ),
        for (final field in eligible)
          queryChoice(
            close,
            field.shown.icon,
            field.name,
            () => set(field.id),
            checked: field.id == chosen?.id,
          ),
        if (primary && chosen?.kind.valueKind == .date) ...[
          const MenuHeading('Dates by'),
          for (final unit in BridgeGroupUnit.values)
            queryChoice(
              close,
              LucideIcons.calendar,
              groupUnitName(unit),
              () => _setGroupUnit(unit),
              checked: unit == groupUnitOf(_tab),
            ),
        ],
        if (primary && chosen != null && _hasEmptyGroups(chosen)) ...[
          const MenuDivider(),
          MenuRow(
            key: const Key('show empty groups'),
            icon: LucideIcons.eye,
            label: 'Show empty groups',
            trailing: Semantics(
              toggled: showsEmptyGroups(_tab, chosen),
              child: SwitchMark(on: showsEmptyGroups(_tab, chosen)),
            ),
            onTap: () =>
                _setEmptyGroups(chosen.id, !showsEmptyGroups(_tab, chosen)),
          ),
        ],
      ]),
    );
  }

  Widget _cardsControl(BridgeDatabase database) {
    Widget button(VoidCallback open) => SetupControl(
      key: const Key('table fields'),
      icon: LucideIcons.layoutList,
      label: 'Fields',
      value: null,
      onTap: open,
    );
    if (_tab.layout == .table) return button(_openFields);
    final excluded = _tab.layout == .calendar
        ? {?_dateOf(database)?.id}
        : {?_groupOf(database)?.id, ?_subGroupOf(database)?.id};
    final fields = _data(database, _cells.numbers, _cells.days).cardable;
    final shown = cardFieldsOf(_tab, fields, excluded);
    return QueryAnchor(
      anchor: (toggle, _) => button(toggle),
      menu: (close) => CardFieldsMenu(
        fields: fields.besideTitle,
        shown: shown,
        custom: _tab.cards != null,
        onSet: (field, {on = false}) => _setCard(fields, excluded, field, on),
        onAll: _overTables
            ? () {
                close();
                _openFields();
              }
            : null,
      ),
    );
  }

  Widget _setupLine(
    BridgeDatabase database,
    List<BridgeSort> sorts,
    List<BridgeFilter> filters,
    NumberFormat numbers,
    String days,
  ) {
    String? sortLabel(BridgeSort sort) {
      final field = database.fields.byId(sort.field);
      if (field == null) return null;
      return '${field.name}, ${sortDirection(field, sort).toLowerCase()}';
    }

    final filterable = [
      for (final field in database.fields)
        if (field.kind != .button && field.kind != .agent) field,
    ];
    return Padding(
      padding: const .only(top: WsMetrics.space1, bottom: WsMetrics.space2),
      child: LayoutBuilder(
        builder: (context, line) {
          final narrow = line.maxWidth < 440;
          final gap = SizedBox(width: narrow ? 0 : WsMetrics.space2);
          Widget room(bool set, Widget control) =>
              Flexible(flex: set && !narrow ? 2 : 1, child: control);
          final search =
              _tab.layout != .calendar &&
              (_searching ||
                  _searchText.text.isNotEmpty ||
                  widget.fullPage && !narrow);
          final months = _tab.layout == .calendar ? _monthControls(days) : null;
          final setup = SizedBox(
            height: 28,
            child: Row(
              children: [
                if (!narrow || !search)
                  Expanded(
                    child: Row(
                      children: [
                        room(
                          _tab.layout == .calendar ||
                              _groupOf(database) != null,
                          _groupControl(database),
                        ),
                        if (_tab.layout != .calendar)
                          if (_groupOf(database) case final group?) ...[
                            gap,
                            room(
                              _subGroupOf(database) != null,
                              _groupControl(database, group),
                            ),
                          ],
                        gap,
                        if (_tab.layout != .calendar)
                          room(
                            sorts.isNotEmpty,
                            QueryAnchor(
                              anchor: (toggle, _) => SetupControl(
                                key: const Key('table sort'),
                                icon: LucideIcons.arrowDownUp,
                                label: 'Sort',
                                value: sorts.isEmpty
                                    ? null
                                    : sorts
                                          .map(sortLabel)
                                          .whereType<String>()
                                          .join(', '),
                                onTap: toggle,
                              ),
                              menu: (close) => SortMenu(
                                fields: database.fields,
                                sorts: sorts,
                                onSet: _setSort,
                              ),
                            ),
                          ),
                        gap,
                        room(
                          filters.isNotEmpty,
                          QueryAnchor(
                            anchor: (toggle, _) => SetupControl(
                              key: const Key('table filter'),
                              icon: LucideIcons.filter,
                              label: 'Filter',
                              value: switch (filters) {
                                [] => null,
                                [final filter] => filterLabel(
                                  filter,
                                  database.fields,
                                  numbers,
                                  shownDays(days),
                                ),
                                _ => '${filters.length} filters',
                              },
                              onTap: filterable.isEmpty ? null : toggle,
                              disabledReason: 'No field can be filtered',
                            ),
                            menu: (close) => FilterMenu(
                              fields: filterable,
                              filters: filters,
                              numbers: numbers,
                              locale: days,
                              offersThisRow: (field) =>
                                  _state.offersThisRow(_page, field.link),
                              onSet: (at, filter) =>
                                  _setFilter(filters.length, at, filter),
                              onClose: close,
                            ),
                          ),
                        ),
                        if (_tab.layout != .table || _overTables) ...[
                          gap,
                          Flexible(child: _cardsControl(database)),
                        ],
                      ],
                    ),
                  ),
                if (months != null)
                  if (narrow) const SizedBox.shrink() else months
                else if (search)
                  narrow
                      ? Expanded(child: _searchField(boxed: true))
                      : SizedBox(width: 200, child: _searchField(boxed: true))
                else
                  LiquidIconButton(
                    key: const Key('table search'),
                    icon: LucideIcons.search,
                    tooltip: 'Search',
                    onPressed: () {
                      _update(() => _searching = true);
                      _searchFocus.requestFocus();
                    },
                  ),
              ],
            ),
          );
          return months == null || !narrow
              ? setup
              : Column(crossAxisAlignment: .end, children: [months, setup]);
        },
      ),
    );
  }

  void _clearSearch() {
    writeText(_searchText, const TextEditingValue());
    _searched('');
  }

  Widget _searchField({required bool boxed}) {
    final ws = context.ws;
    return Focus(
      onKeyEvent: (_, event) {
        if (event is! KeyDownEvent || event.logicalKey != .escape) {
          return .ignored;
        }
        _clearSearch();
        _update(() => _searching = false);
        return .handled;
      },
      child: Container(
        height: 28,
        padding: const .symmetric(horizontal: WsMetrics.space3),
        decoration: roundedBox(null, border: ws.borderStrong),
        child: Row(
          children: [
            Icon(LucideIcons.search, size: 14, color: ws.textFaint),
            const SizedBox(width: WsMetrics.space2),
            Expanded(
              child: TapRegion(
                onTapOutside: (_) {
                  if (_searchText.text.isEmpty) {
                    _update(() => _searching = false);
                  }
                },
                child: TextField(
                  key: const Key('table search field'),
                  controller: _searchText,
                  focusNode: _searchFocus,
                  onChanged: _searched,
                  style: compactStyle(ws.text),
                  decoration: .collapsed(
                    hintText: 'Search',
                    hintStyle: TextStyle(color: ws.textFaint),
                  ),
                ),
              ),
            ),
            ListenableBuilder(
              listenable: _searchText,
              builder: (context, _) => _searchText.text.isEmpty
                  ? const SizedBox.shrink()
                  : TapButton(
                      key: const Key('table search clear'),
                      label: 'Clear search',
                      onTap: () {
                        _clearSearch();
                        _searchFocus.requestFocus();
                      },
                      child: Padding(
                        padding: const .only(left: WsMetrics.space2),
                        child: Icon(
                          LucideIcons.x,
                          size: 14,
                          color: ws.textFaint,
                        ),
                      ),
                    ),
            ),
          ],
        ),
      ),
    );
  }
}
