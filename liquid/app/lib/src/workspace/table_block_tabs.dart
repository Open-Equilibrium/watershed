part of 'table_block.dart';

extension _TableBlockTabs on _TableBlockState {
  void _toggleFold(BridgeCell value) {
    final shut = folds(_tab.folded, value);
    _edit(
      (now) => folds(now.folded, value) == shut
          ? copiedTab(now, folded: foldedToggled(now.folded, value))
          : now,
    );
  }

  void _toggleSubFold(BridgeCell value) {
    final shut = folds(_tab.subFolded, value);
    _edit(
      (now) => folds(now.subFolded, value) == shut
          ? copiedTab(now, subFolded: foldedToggled(now.subFolded, value))
          : now,
    );
  }

  void _setHidden(BridgeField field, BridgeCell value, bool hidden) =>
      _edit((now) => hidingGroup(now, field.id, value, hidden: hidden));

  void _setLimit(String field, BridgeCell value, int? rows) => _edit(
    (now) => copiedTab(now, limits: limitedTo(now, field, value, rows)),
  );

  BridgeTab get _tab {
    if (_linkedTab case final tab?) return tab;
    final tabs = widget.view.tabs;
    final tab = tabs.byId(_tabId) ?? tabs.firstOrNull;
    return tab == null ? tabOfLayout(.table) : _shown(tab);
  }

  BridgeTab _shown(BridgeTab tab) => _pendingTab(tab).value;

  List<BridgeTab> get _tabs => widget.view.tabs.map(_shown).toList();

  PendingSetup<BridgeTab> _pendingTab(BridgeTab tab) {
    final (state, page, view) = (_state, _page, widget.view.id);
    return PendingSetup(state, 'tab/$view/${tab.id}', tab, tab, () async {
      if (page.isEmpty) {
        final read = await state.read(query(.tableViews, block: view));
        final opened = read.views.single;
        if (opened.id != view) throw 'its tab is gone';
        return opened.tabs.byId(tab.id) ?? (throw 'its tab is gone');
      }
      for (var start = 0; ; start += window) {
        final read = await state.read(query(.views, page: page, start: start));
        final found = read.views.where((kept) => kept.id == view).firstOrNull;
        if (found?.tabs.byId(tab.id) case final stored?) return stored;
        if (read.views.length < window) throw 'its tab is gone';
      }
    });
  }

  Future<void> _edit(BridgeTab Function(BridgeTab now) change, {String? tab}) {
    if (_linkedTab case final local?) {
      _linkedTab = change(local);
      _setupChanged();
      return Future.value();
    }
    final shown = widget.view.tabs.byId(tab ?? _tab.id);
    if (shown == null) return Future.value();
    final was = _shown(shown);
    final saved = _pendingTab(shown).edit(
      change,
      (next) => widget.views.writing(
        _tabWrite(.setTab, tab: next.id, tabs: [was, next]),
        const [],
      ),
    );
    unawaited(saved.onError((Object _, _) {}).whenComplete(_setupChanged));
    _setupChanged();
    return saved;
  }

  void _setupChanged() {
    if (!mounted) return;
    _update(() {});
    _compareShown();
  }

  void _compareShown() {
    final (before, now) = (_shownTab, _tab);
    _shownTab = now;
    if (before.id != now.id || before.layout != now.layout) {
      _listEntry = null;
      _newSelected = null;
      afterBuild(() {
        _picks.clear();
        _range.drop();
        _state.clearViewStatus();
      });
    }
    if (!sameContent(before.totals, now.totals)) unawaited(_totalsChanged());
    if (!sameSetup(before, now)) {
      if (before.id == now.id) _toTop();
      unawaited(_rows.reread());
    }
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
    _cells.finish();
    _tabId = id;
    _setupChanged();
  }

  void _select(String id) {
    _choose(id);
    _state.workspace.remember(key: _remembered, value: id).ignore();
  }

  BridgeMutation _tabWrite(
    BridgeMutationKind kind, {
    String? tab,
    String? after,
    List<BridgeTab> tabs = const [],
    List<String>? named,
  }) => mutation(
    kind,
    page: _table.onPage,
    block: _page.isEmpty ? _block : null,
    view: _page.isEmpty ? null : widget.view.id,
    tab: tab ?? _tab.id,
    named: named,
    after: after,
    tabs: tabs,
  );

  Future<void> _addTab(BridgeTab tab, {String? after}) async {
    final names = _tabs.map((shown) => shown.name).toSet();
    final base = tab.name;
    for (var n = 2; names.contains(tab.name); n++) {
      tab = copiedTab(tab, name: '$base $n');
    }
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
    unawaited(_write(remove));
  }

  Widget _tabStrip() => TabStrip(
    finishing: _state.finishing,
    tabs: _tabs,
    active: _tab.id,
    onSelect: _select,
    onAdd: (layout) => unawaited(_addTab(tabOfLayout(layout))),
    onRename: (tab, name) =>
        _edit((now) => copiedTab(now, name: name), tab: tab),
    onLayout: (tab, layout) =>
        _edit((now) => copiedTab(now, layout: layout), tab: tab),
    onDuplicate: (tab) => unawaited(
      _addTab(_tabs.firstWhere((shown) => shown.id == tab), after: tab),
    ),
    onDelete: _deleteTab,
    onMove: (tab, after) =>
        _setQuery(_tabWrite(.moveTab, tab: tab, after: after)),
  );
}
