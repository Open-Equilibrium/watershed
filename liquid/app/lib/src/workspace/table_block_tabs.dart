part of 'table_block.dart';

extension _TableBlockTabs on _TableBlockState {
  void _toggleFold(BridgeCell value) {
    final shut = folds(_tab, value);
    _edit(
      BridgeMutationKind.setTabFolded,
      (now) => folds(now, value) == shut
          ? copiedTab(now, folded: foldedToggled(now, value))
          : now,
    );
  }

  List<BridgeTab> get _tabs => [
    for (final tab in widget.view.tabs) _pendingTabs[tab.id]?.value ?? tab,
  ];

  BridgeTab get _tab =>
      _tabs.byId(_tabId) ??
      _tabs.firstOrNull ??
      tabOfLayout(BridgeLayout.table);

  void _edit(
    BridgeMutationKind kind,
    BridgeTab Function(BridgeTab now) change, {
    String? tab,
  }) {
    final id = tab ?? _tab.id;
    _pendingTabs
        .putIfAbsent(
          id,
          () => PendingSetup(
            _state,
            accepted: () =>
                widget.view.tabs.byId(id) ?? tabOfLayout(BridgeLayout.table),
            refused: _setupChanged,
          ),
        )
        .edit(
          change,
          (next) => _table.write(
            mutation(
              kind,
              page: _page,
              view: widget.view.id,
              tab: id,
              text: next.name,
              field: kind == BridgeMutationKind.setTabDate
                  ? next.date
                  : next.group,
              layout: next.layout,
              sorts: next.sorts,
              filters: next.filters,
              groupUnit: next.groupUnit,
              cardFields: next.cards,
              on: next.week,
              tabs: [next],
            ),
          ),
        )
        .ignore();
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
    if (!sameTotals(before.totals, now.totals)) unawaited(_totalsChanged());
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
    String? field,
    String? after,
    List<BridgeTab> tabs = const [],
    BridgeTotal? total,
  }) => mutation(
    kind,
    page: _page,
    view: widget.view.id,
    tab: tab ?? _tab.id,
    text: text,
    field: field,
    after: after,
    tabs: tabs,
    total: total,
  );

  Future<void> _addTab(BridgeTab tab, {String? after}) async {
    try {
      final added = await _table.write(
        _tabWrite(
          BridgeMutationKind.addTab,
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
    final remove = _tabWrite(BridgeMutationKind.removeTab, tab: id);
    final waiting = _pendingTabs[id]?.done ?? Future<void>.value();
    unawaited(waiting.then((_) => _write(remove)));
  }

  Widget _tabStrip() => TabStrip(
    tabs: _tabs,
    active: _tab.id,
    onSelect: _select,
    onAdd: (layout) => unawaited(_addTab(tabOfLayout(layout))),
    onRename: (tab, name) => _edit(
      BridgeMutationKind.renameTab,
      (now) => name == now.name ? now : copiedTab(now, name: name),
      tab: tab,
    ),
    onLayout: (tab, layout) => _edit(
      BridgeMutationKind.setTabLayout,
      (now) => layout == now.layout ? now : copiedTab(now, layout: layout),
      tab: tab,
    ),
    onDuplicate: (tab) => unawaited(
      _addTab(_tabs.firstWhere((shown) => shown.id == tab), after: tab),
    ),
    onDelete: _deleteTab,
    onMove: (tab, after) => _setQuery(
      _tabWrite(BridgeMutationKind.moveTab, tab: tab, after: after),
    ),
  );
}
