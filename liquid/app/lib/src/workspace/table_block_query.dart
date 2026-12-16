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
    _setSorts(switch (only) {
      final sort? when sort.field == field.id && !sort.descending => [
        BridgeSort(field: field.id, descending: true),
      ],
      final sort? when sort.field == field.id => const [],
      _ => [BridgeSort(field: field.id, descending: false)],
    });
  }

  void _setSorts(List<BridgeSort> sorts) {
    if (widget.fullPage) {
      if (listEquals(sorts, _pageSorts)) return;
      _update(() => _pageSorts = sorts);
      _toTop();
      unawaited(_rows.reread());
      return;
    }
    if (listEquals(sorts, _tab.sorts)) return;
    _setQuery(_tabWrite(BridgeMutationKind.setTabSort, sorts: sorts));
  }

  void _setFilters(List<BridgeFilter> filters) {
    if (sameFilters(filters, _tab.filters)) return;
    _setQuery(_tabWrite(BridgeMutationKind.setTabFilter, filters: filters));
  }

  void _setGroup(String? field) {
    if (field == _tab.group) return;
    _setQuery(_tabWrite(BridgeMutationKind.setTabGroup, field: field));
  }

  void _setCards(List<String>? cards) {
    if (listEquals(cards, _tab.cards)) return;
    _setQuery(_tabWrite(BridgeMutationKind.setTabCards, cardFields: cards));
  }

  void _setWeek(bool week) {
    if (week == _tab.week) return;
    _setQuery(_tabWrite(BridgeMutationKind.setTabWeek, on: week));
  }

  void _setGroupUnit(BridgeGroupUnit unit) {
    if (unit == groupUnitOf(_tab)) return;
    _setQuery(_tabWrite(BridgeMutationKind.setTabGroupUnit, groupUnit: unit));
  }

  void _setDate(String? field) {
    if (field == _tab.date) return;
    _setQuery(_tabWrite(BridgeMutationKind.setTabDate, field: field));
  }

  bool _isField(String id) =>
      _database?.fields.any((field) => field.id == id) ?? false;

  List<BridgeSort> get _liveSorts => [
    for (final sort in widget.fullPage ? _pageSorts : _tab.sorts)
      if (_isField(sort.field)) sort,
  ];
  List<BridgeFilter> get _liveFilters => [
    for (final filter in _tab.filters)
      if (_isField(filter.field)) filter,
  ];

  Widget _groupControl(BridgeDatabase database) {
    final calendar = _tab.layout == BridgeLayout.calendar;
    final chosen = calendar ? _dateOf(database) : _groupOf(database);
    final eligible = [
      for (final field in database.fields)
        if (calendar
            ? field.kind == BridgeFieldKind.date
            : groupable.contains(field.kind))
          field,
    ];
    return QueryAnchor(
      anchor: (toggle, _) => SetupControl(
        key: Key(calendar ? 'table date' : 'table group'),
        icon: calendar ? LucideIcons.calendar : LucideIcons.layoutList,
        label: calendar ? 'Date' : 'Group',
        value: chosen?.name,
        onTap: toggle,
      ),
      menu: (close) => ChoiceMenu(
        title: calendar ? 'Date' : 'Group by',
        onClose: close,
        hint: calendar ? 'Date fields' : 'Fields to group by',
        sections: [
          (
            label: null,
            choices: [
              if (!calendar && _tab.layout == BridgeLayout.table)
                (
                  icon: LucideIcons.x,
                  label: 'None',
                  checked: chosen == null,
                  onTap: () => _setGroup(null),
                ),
              for (final field in eligible)
                (
                  icon: fieldKindIcon(field.kind),
                  label: field.name,
                  checked: field.id == chosen?.id,
                  onTap: () =>
                      calendar ? _setDate(field.id) : _setGroup(field.id),
                ),
            ],
          ),
          if (!calendar && chosen?.kind == BridgeFieldKind.date)
            (
              label: 'Dates by',
              choices: [
                for (final unit in BridgeGroupUnit.values)
                  (
                    icon: LucideIcons.calendar,
                    label: groupUnitName(unit),
                    checked: unit == groupUnitOf(_tab),
                    onTap: () => _setGroupUnit(unit),
                  ),
              ],
            ),
        ],
      ),
    );
  }

  Widget _cardsControl(BridgeDatabase database) {
    final excluded = _tab.layout == BridgeLayout.calendar
        ? _dateOf(database)?.id
        : _groupOf(database)?.id;
    final shown = cardFieldsOf(_tab, database.fields, excluded);
    return QueryAnchor(
      anchor: (toggle, _) => SetupControl(
        key: const Key('table fields'),
        icon: LucideIcons.layoutList,
        label: 'Fields',
        value: null,
        onTap: toggle,
      ),
      menu: (close) => CardFieldsMenu(
        fields: database.fields.skip(1).toList(),
        shown: shown,
        custom: _tab.cards != null,
        onSet: _setCards,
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
      final field = database.fields
          .where((field) => field.id == sort.field)
          .firstOrNull;
      if (field == null) return null;
      return '${field.name}, ${sort.descending ? 'descending' : 'ascending'}';
    }

    final filterable = [
      for (final field in database.fields)
        if (field.kind != BridgeFieldKind.button) field,
    ];
    return Padding(
      padding: const EdgeInsets.only(
        top: WsMetrics.space1,
        bottom: WsMetrics.space2,
      ),
      child: SizedBox(
        height: 28,
        child: Row(
          children: [
            Expanded(
              child: Row(
                children: [
                  Flexible(child: _groupControl(database)),
                  const SizedBox(width: WsMetrics.space2),
                  if (_tab.layout != BridgeLayout.calendar)
                    Flexible(
                      child: QueryAnchor(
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
                          onSet: _setSorts,
                        ),
                      ),
                    ),
                  const SizedBox(width: WsMetrics.space2),
                  Flexible(
                    child: QueryAnchor(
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
                        onSet: _setFilters,
                        onClose: close,
                        beginRequest: () => widget.views.beginRequest(),
                      ),
                    ),
                  ),
                  if (_tab.layout != BridgeLayout.table) ...[
                    const SizedBox(width: WsMetrics.space2),
                    Flexible(child: _cardsControl(database)),
                  ],
                ],
              ),
            ),
            if (_tab.layout == BridgeLayout.calendar)
              _monthControls(days)
            else if (_searching)
              SizedBox(width: 200, child: _searchField(boxed: true))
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
        if (event is! KeyDownEvent ||
            event.logicalKey != LogicalKeyboardKey.escape) {
          return KeyEventResult.ignored;
        }
        _clearSearch();
        if (!widget.fullPage) _update(() => _searching = false);
        return KeyEventResult.handled;
      },
      child: Container(
        height: 28,
        padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space3),
        decoration: BoxDecoration(
          border: Border.all(color: ws.borderStrong),
          borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
        ),
        child: Row(
          children: [
            Icon(LucideIcons.search, size: 14, color: ws.textFaint),
            const SizedBox(width: WsMetrics.space2),
            Expanded(
              child: TapRegion(
                onTapOutside: (_) {
                  if (_searchText.text.isEmpty && !widget.fullPage) {
                    _update(() => _searching = false);
                  }
                },
                child: TextField(
                  key: const Key('table search field'),
                  controller: _searchText,
                  focusNode: _searchFocus,
                  onChanged: _searched,
                  style: TextStyle(
                    fontSize: WsMetrics.fsCompact,
                    color: ws.text,
                  ),
                  decoration: InputDecoration.collapsed(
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
                  : Semantics(
                      button: true,
                      label: 'Clear search',
                      child: GestureDetector(
                        key: const Key('table search clear'),
                        behavior: HitTestBehavior.opaque,
                        onTap: () {
                          _clearSearch();
                          _searchFocus.requestFocus();
                        },
                        child: Padding(
                          padding: const EdgeInsets.only(
                            left: WsMetrics.space2,
                          ),
                          child: Icon(
                            LucideIcons.x,
                            size: 14,
                            color: ws.textFaint,
                          ),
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
