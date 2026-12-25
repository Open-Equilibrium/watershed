part of 'table_block.dart';

extension _TableBlockTabs on _TableBlockState {
  void _toggleFold(BridgeCell value) => _edit(
    _tabWrite(
      .setTabFolded,
      tabs: [tabOfLayout(.table, folded: foldedToggled(_tab.folded, value))],
    ),
  );

  void _toggleSubFold(BridgeCell value) => _edit(
    _tabWrite(
      .setTabSubFolded,
      tabs: [
        tabOfLayout(.table, subFolded: foldedToggled(_tab.subFolded, value)),
      ],
    ),
  );

  void _setHidden(BridgeField field, BridgeCell value, bool hidden) => _edit(
    _tabWrite(.setTabHidden, field: field.id, cell: unnamed(value), on: hidden),
  );

  void _setLimit(String field, BridgeCell value, int? rows) => _edit(
    _tabWrite(.setTabLimit, field: field, cell: unnamed(value), limit: rows),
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

  void _edit(BridgeMutation edit) {
    final shown = widget.view.tabs.byId(edit.tab);
    if (shown == null) return;
    _pendingTab(shown)
        .edit(
          (now) => tabAfter(tab: now, edit: edit),
          (_) => widget.views.write(edit, const [], shouldReport: unreported),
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

  void _compareShown() {
    final (before, now) = (_shownTab, _tab);
    _shownTab = now;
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
    String? text,
    BridgeLayout layout = .table,
    String? field,
    BridgeGroupUnit? groupUnit,
    List<String>? cards,
    List<BridgeSort> sorts = const [],
    List<BridgeFilter> filters = const [],
    String? after,
    List<BridgeTab> tabs = const [],
    BridgeTotal? total,
    BridgeCell? cell,
    int? limit,
    bool on = false,
  }) => mutation(
    kind,
    page: _page,
    view: widget.view.id,
    tab: tab ?? _tab.id,
    text: text,
    layout: layout,
    field: field,
    groupUnit: groupUnit,
    cardFields: cards,
    sorts: sorts,
    filters: filters,
    after: after,
    tabs: tabs,
    total: total,
    cell: cell,
    limit: limit,
    on: on,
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
    onRename: (tab, name) => _edit(_tabWrite(.renameTab, tab: tab, text: name)),
    onLayout: (tab, layout) =>
        _edit(_tabWrite(.setTabLayout, tab: tab, layout: layout)),
    onDuplicate: (tab) => unawaited(
      _addTab(_tabs.firstWhere((shown) => shown.id == tab), after: tab),
    ),
    onDelete: _deleteTab,
    onMove: (tab, after) =>
        _setQuery(_tabWrite(.moveTab, tab: tab, after: after)),
  );
}
