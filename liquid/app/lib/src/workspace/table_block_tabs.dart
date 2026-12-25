part of 'table_block.dart';

extension _TableBlockTabs on _TableBlockState {
  void _toggleFold(BridgeCell value) {
    final shut = folds(_tab.folded, value);
    _edit(
      .setTabFolded,
      (now) => folds(now.folded, value) == shut
          ? copiedTab(now, folded: foldedToggled(now.folded, value))
          : now,
    );
  }

  void _toggleSubFold(BridgeCell value) {
    final shut = folds(_tab.subFolded, value);
    _edit(
      .setTabSubFolded,
      (now) => folds(now.subFolded, value) == shut
          ? copiedTab(now, subFolded: foldedToggled(now.subFolded, value))
          : now,
    );
  }

  void _setHidden(BridgeField field, BridgeCell value, bool hidden) => _edit(
    .setTabHidden,
    (now) => hidingGroup(now, field.id, value, hidden: hidden),
    field: field.id,
    cell: unnamed(value),
    on: hidden,
  );

  void _setLimit(String field, BridgeCell value, int? rows) => _edit(
    .setTabLimit,
    (now) => copiedTab(now, limits: limitedTo(now, field, value, rows)),
    field: field,
    cell: unnamed(value),
    limit: rows,
  );

  BridgeTab get _tab {
    final tabs = widget.view.tabs;
    final tab = tabs.byId(_tabId) ?? tabs.firstOrNull;
    return tab == null ? tabOfLayout(.table) : _shown(tab);
  }

  BridgeTab _shown(BridgeTab tab) => _pendingTab(tab).value;

  List<BridgeTab> get _tabs => widget.view.tabs.map(_shown).toList();

  PendingSetup<BridgeTab> _pendingTab(BridgeTab tab) {
    final (state, page, view) = (_state, _page, widget.view.id);
    return PendingSetup(state, 'tab/$view/${tab.id}', tab, tab, () async {
      for (var start = 0; ; start += window) {
        final read = await state.read(query(.views, page: page, start: start));
        final found = read.views.where((kept) => kept.id == view).firstOrNull;
        if (found?.tabs.byId(tab.id) case final stored?) return stored;
        if (read.views.length < window) throw 'its tab is gone';
      }
    });
  }

  void _edit(
    BridgeMutationKind kind,
    BridgeTab Function(BridgeTab now) change, {
    String? tab,
    String? field,
    BridgeCell? cell,
    int? limit,
    bool? on,
  }) {
    final shown = widget.view.tabs.byId(tab ?? _tab.id);
    if (shown == null) return;
    _pendingTab(shown)
        .edit(
          change,
          (next) => widget.views.write(
            _tabWrite(
              kind,
              tab: next.id,
              setup: next,
              field: field,
              cell: cell,
              limit: limit,
              on: on,
            ),
            const [],
            shouldReport: unreported,
          ),
        )
        .onError((Object _, _) {})
        .whenComplete(_setupChanged);
    _setupChanged();
  }

  void _setupChanged() {
    if (!mounted) return;
    _update(() {});
    _compareShown();
  }

  void _watchDay() =>
      _newDay.watch(!widget.fullPage && readsToday(_shownTab.filters));

  void _compareShown() {
    final (before, now) = (_shownTab, _tab);
    _shownTab = now;
    _watchDay();
    if (!sameContent(before.totals, now.totals)) unawaited(_totalsChanged());
    if (!sameSetup(before, now)) _tabChanged();
  }

  String get _remembered => 'tab/${widget.view.id}';

  Future<void> _recall() async {
    try {
      final id = await _state.workspace.remembered(key: _remembered);
      if (!mounted || id == null || _tabId != null) return;
      if (widget.view.tabs.any((tab) => tab.id == id)) _choose(id);
    } on Object {
      return;
    }
  }

  void _choose(String id) {
    if (id == _tab.id && _tabId != null) return;
    _tabId = id;
    _setupChanged();
  }

  void _select(String id) {
    _choose(id);
    _state.workspace.remember(key: _remembered, value: id).ignore();
  }

  void _tabChanged() {
    _toTop();
    unawaited(_rows.reread());
  }

  BridgeMutation _tabWrite(
    BridgeMutationKind kind, {
    String? tab,
    BridgeTab? setup,
    String? text,
    String? field,
    String? after,
    List<BridgeTab> tabs = const [],
    BridgeTotal? total,
    BridgeCell? cell,
    int? limit,
    bool? on,
  }) => mutation(
    kind,
    page: _page,
    view: widget.view.id,
    tab: tab ?? _tab.id,
    text: text ?? setup?.name,
    field: switch (kind) {
      .setTabDate => setup?.date,
      .setTabSubGroup => setup?.subGroup,
      _ => field ?? setup?.group,
    },
    layout: setup?.layout ?? .table,
    sorts: setup?.sorts ?? const [],
    filters: setup?.filters ?? const [],
    groupUnit: setup?.groupUnit,
    cardFields: setup?.cards,
    on: on ?? setup?.week ?? false,
    after: after,
    tabs: [...tabs, ?setup],
    total: total,
    cell: cell,
    limit: limit,
  );

  Future<void> _addTab(BridgeTab tab, {String? after}) async {
    try {
      final added = await _table.write(
        _tabWrite(
          .addTab,
          after: after ?? widget.view.tabs.lastOrNull?.id,
          tabs: [tab],
        ),
      );
      if (mounted && added.tab != null) _select(added.tab!);
    } on Object {
      return;
    }
  }

  void _deleteTab(String id) {
    final tabs = widget.view.tabs;
    if (id == _tab.id) {
      final at = tabs.indexWhere((tab) => tab.id == id);
      final next = at > 0 ? tabs[at - 1] : tabs.elementAtOrNull(at + 1);
      if (next != null) _select(next.id);
    }
    final remove = _tabWrite(.removeTab, tab: id);
    unawaited(_state.settled.then((_) => _write(remove)));
  }

  Widget _tabStrip() => TabStrip(
    tabs: _tabs,
    active: _tab.id,
    onSelect: _select,
    onAdd: (layout) => unawaited(_addTab(tabOfLayout(layout))),
    onRename: (tab, name) =>
        _edit(.renameTab, (now) => copiedTab(now, name: name), tab: tab),
    onLayout: (tab, layout) =>
        _edit(.setTabLayout, (now) => copiedTab(now, layout: layout), tab: tab),
    onDuplicate: (tab) => unawaited(
      _addTab(_tabs.firstWhere((shown) => shown.id == tab), after: tab),
    ),
    onDelete: _deleteTab,
    onMove: (tab, after) =>
        _setQuery(_tabWrite(.moveTab, tab: tab, after: after)),
  );
}
