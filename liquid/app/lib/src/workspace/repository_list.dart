import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter/semantics.dart';

import '../agent/pull_request_order.dart';
import '../agent/right_panel.dart';
import '../agent/session_menus.dart';
import '../agent/issue_views.dart';
import '../controls.dart';
import '../format.dart';
import '../menu.dart';
import '../rust/api/session.dart';
import '../rust/api/source.dart';
import '../session/backend.dart';
import '../session/github_remote.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'lookup.dart';
import 'paste.dart' show writeClipboard;
import 'repository_columns.dart';
import 'repository_menus.dart';
import 'repository_notice.dart';
import 'repository_peek.dart';
import 'repository_reads.dart';
import 'repository_rows.dart';
import 'repository_source_actions.dart';
import 'repository_tabs.dart';
import 'repository_toolbar.dart';
import 'section/section_links.dart' show sourceLinkOf;
import 'source_kind.dart' show sourceListName;
import 'workspace_state.dart';

class SwitchPartIntent extends Intent {
  const SwitchPartIntent();
}

class RepositoryListPage extends StatefulWidget {
  const RepositoryListPage({
    super.key,
    required this.state,
    required this.open,
    required this.session,
    this.reads,
    required this.onChangeRepository,
    required this.onRemoveSource,
  });

  final WorkspaceState state;
  final OpenPage open;
  final SessionState session;
  final RepositoryReads? reads;

  final VoidCallback onChangeRepository;
  final VoidCallback onRemoveSource;

  @override
  State<RepositoryListPage> createState() => _RepositoryListPageState();
}

const _rowHeight = 34.0;
const _menuWidth = 32.0;
const _titleRoom = 240.0;
const _narrowColumns = {'title', 'number'};

BridgeSourceTabSetup _setup(
  BridgeSourceTabSetup setup, {
  List<BridgeSourceFilter>? filters,
  ValueGetter<String?>? sort,
  List<String>? hidden,
}) => BridgeSourceTabSetup(
  filters: filters ?? setup.filters,
  sort: sort == null ? setup.sort : sort(),
  hidden: hidden ?? setup.hidden,
  order: setup.order,
);

class _RepositoryListPageState extends State<RepositoryListPage> {
  late final RepositoryReads _reads;
  final _grid = FocusNode(debugLabel: 'repository grid');
  final _scroll = ScrollController();
  List<BridgeSourceTab> _tabs = const [];
  BridgeSourceTab? _tab;
  RepositoryList? _list;
  List<BridgeHostThread> _threads = const [];
  Timer? _searchDelay;
  String _search = '';
  String? _focusKey;
  RepositoryRow? _peek;
  Future<RepositoryCheckout?>? _peekCheckout;
  var _expanded = false;
  final _peekFocus = FocusNode(debugLabel: 'repository peek');
  final _menu = GlobalKey<MenuButtonState<VoidCallback>>();
  final _hover = ValueNotifier<String?>(null);
  final _sizes = PullRequestSizes();

  BridgeSource? _source;
  String? _environment;
  List<CheckoutHost>? _checkoutHosts;
  late final StreamSubscription<String> _rereads;
  late final AppLifecycleListener _front;

  BridgeSourceList get _kind => widget.open.list!;

  String? get _sort => _tab?.setup.sort;

  Set<String> get _hidden => {...?_tab?.setup.hidden};

  Map<String, String> get _values => {
    for (final filter in _tab?.setup.filters ?? const <BridgeSourceFilter>[])
      filter.field: filter.value,
  };

  List<FilterSection> get _filters => filtersOf(_kind, _list?.rows ?? const []);

  @override
  void initState() {
    super.initState();
    _reads = widget.reads ?? SessionRepositoryReads(widget.session);
    widget.state.sources(widget.open.area).addListener(_sourcesChanged);
    _sizes.addListener(() => setState(() {}));
    _rereads = widget.state.rereads.listen((source) {
      if (source == widget.open.source) unawaited(_reread());
    });
    _front = AppLifecycleListener(
      onHide: () => _list?.watch(false),
      onShow: _shown,
    );
    unawaited(_load());
  }

  @override
  void dispose() {
    widget.state.sources(widget.open.area).removeListener(_sourcesChanged);
    unawaited(_rereads.cancel());
    _front.dispose();
    _list?.watch(false);
    _list?.removeListener(_changed);
    _searchDelay?.cancel();
    _grid.dispose();
    _peekFocus.dispose();
    _hover.dispose();
    _sizes.dispose();
    _scroll.dispose();
    super.dispose();
  }

  BridgeSource? _sourceIn(List<BridgeSource> sources) =>
      sources.byId(widget.open.source);

  Future<BridgeSource?> _readSource() async =>
      _sourceIn(await widget.state.workspace.sources(area: widget.open.area));

  Future<void> _load() async {
    final source = await _readSource();
    final readThrough = await widget.state.workspace.readThrough(
      sourceId: widget.open.source!,
    );
    final environment = readThrough ?? _reads.threadsEnvironment;
    if (!mounted) return;
    final shown = _tab?.id;
    if (environment != _environment ||
        source?.repository != _source?.repository) {
      _setPeek(null);
      _threads = const [];
    }
    setState(() {
      _source = source;
      _environment = environment;
      _checkoutHosts = null;
    });
    unawaited(_readThreads());
    unawaited(_followRename());
    await _reloadTabs(shown);
    if (widget.open.peek case final row? when mounted && shown == null) {
      _showFound(row);
    }
  }

  Future<void> _readThreads() async {
    final repository = _source?.repository;
    final environment = _environment;
    if (repository == null) return;
    final List<BridgeHostThread> threads;
    try {
      threads = await _reads.threads(repository, environment);
    } on Object {
      return;
    }
    if (mounted &&
        repository == _source?.repository &&
        environment == _environment) {
      setState(() => _threads = threads);
    }
  }

  @override
  void didUpdateWidget(RepositoryListPage old) {
    super.didUpdateWidget(old);
    final want = widget.open.tab;
    if (want != null && !identical(widget.open, old.open) && want != _tab?.id) {
      if (_tabs.byId(want) case final tab?) {
        _select(tab);
      }
    }
    final row = widget.open.peek;
    if (row != null && !identical(row, old.open.peek) && _tab != null) {
      _showFound(row);
    }
  }

  void _showFound(RepositoryRow row) {
    setState(() => _focusKey = row.key);
    _setPeek(row);
  }

  Future<void> _followRename() async {
    final source = _source;
    final repository = source?.repository;
    if (source == null || repository == null) return;
    final lookup = await _reads.lookup(repository, _environment);
    final now = lookup.repository;
    final to = now == null ? null : repositoryOf(now.nameWithOwner);
    if (!mounted || now == null || !now.renamed || to == null) return;
    try {
      await widget.state.workspace.followRepositoryRename(
        sourceId: source.id,
        repositoryTo: to,
      );
    } on Object catch (error) {
      widget.state.report('Liquid did not follow GitHub’s rename: $error');
      return;
    }
    widget.state.inform('Followed GitHub’s rename of the repository.');
    await _reloadSource();
    unawaited(_readThreads());
    final list = _list;
    final renamed = _source;
    if (list == null || renamed == null || !mounted) return;
    _bind(list, renamed);
    _refresh();
  }

  Future<void> _reloadTabs(String? select, {bool keep = false}) async {
    final all = await widget.state.workspace.sourceTabs(
      sourceId: widget.open.source!,
    );
    if (!mounted) return;
    final tabs = [
      for (final tab in all)
        if (tab.list == _kind) tab,
    ];
    setState(() => _tabs = tabs);
    if (tabs.isEmpty) return;
    final want = select ?? widget.open.tab;
    final chosen = tabs.byId(want) ?? tabs.first;
    if (!keep || chosen.id != _tab?.id) return _select(chosen);
    final before = _query();
    setState(() => _tab = chosen);
    _measure();
    if (_query() != before) _refresh();
  }

  Future<void> _edit(
    BridgeSourceTabSetup Function(BridgeSourceTabSetup setup) change,
  ) async {
    final tab = _tab;
    if (tab == null) return;
    try {
      await widget.state.workspace.updateSourceTab(
        sourceId: widget.open.source!,
        tabId: tab.id,
        name: tab.name,
        tabSetup: change(tab.setup),
      );
    } on Object catch (error) {
      widget.state.report('Liquid did not save this View tab: $error');
      return;
    }
    await _reloadTabs(tab.id, keep: true);
  }

  void _select(BridgeSourceTab tab) {
    final source = _source;
    final repository = source?.repository;
    if (source == null || repository == null) return;
    _list?.watch(false);
    _list?.removeListener(_changed);
    final list = widget.state.repositoryLists.of(
      '${source.id}/${_kind.name}/${tab.id}',
    );
    _bind(list, source);
    list.addListener(_changed);
    list.watch(true);
    if (tab.id != _tab?.id) _setPeek(null);
    setState(() {
      _tab = tab;
      _list = list;
    });
    _refresh();
  }

  void _shown() {
    final list = _list;
    if (list == null) return;
    list.watch(true);
    final read = list.refreshedAt;
    if (read == null || DateTime.now().difference(read) >= list.interval) {
      _refresh();
    }
  }

  void _bind(RepositoryList list, BridgeSource source) => list.bind(
    reads: _reads,
    repository: source.repository!,
    environment: _environment,
    onNotFound: () => widget.state.repositoryLists.forget(source.id),
  );

  Future<void> _reloadSource() async {
    final source = await _readSource();
    if (mounted) setState(() => _source = source);
  }

  void _changed() {
    if (!mounted) return;
    setState(() {});
    _measure();
    final problem = _list?.problem;
    final repository = _source?.repository;
    if (_checkoutHosts == null &&
        repository != null &&
        (problem == RepositoryProblem.unreachable ||
            problem == RepositoryProblem.noCheckout)) {
      _checkoutHosts = const [];
      unawaited(
        checkoutHostsOf(widget.session, repository).then((hosts) {
          if (mounted) setState(() => _checkoutHosts = hosts);
        }),
      );
    }
  }

  Future<void> _reread() async {
    _list?.forgetThreads();
    await _load();
  }

  void _sourcesChanged() {
    final before = _source?.repository;
    final after = _sourceIn(widget.state.sources(widget.open.area).value)
        ?.repository;
    if (after == null) return;
    if (before != null &&
        before.owner == after.owner &&
        before.name == after.name) {
      return;
    }
    unawaited(_load());
  }

  List<IssueView> get _savedViews => _kind != BridgeSourceList.issues
      ? const []
      : [
          for (final view in issueViews.value)
            if (_tabs.every((tab) => tab.name != view.name)) view,
        ];

  Future<void> _addView(IssueView view) async {
    try {
      final id = await widget.state.workspace.addSourceTab(
        sourceId: widget.open.source!,
        after: _tabs.isEmpty ? null : _tabs.last.id,
        list: _kind,
        name: view.name,
        tabSetup: sourceTabSetupOf(view.filters),
      );
      await _reloadTabs(id);
    } on Object catch (error) {
      widget.state.report('Liquid did not add this View tab: $error');
    }
  }

  RepositoryQuery _query() =>
      RepositoryQuery(list: _kind, filters: _values, search: _search);

  void _refresh() {
    if (_list == null) return;
    unawaited(_list!.refresh(_query()));
  }

  void _askRefresh() {
    final list = _list;
    if (list == null) return;
    unawaited(_readAsked(list));
  }

  Future<void> _readAsked(RepositoryList list) async {
    list.forgetThreads();
    await list.refresh(_query());
    if (!mounted || list.problem != null) return;
    unawaited(
      SemanticsService.sendAnnouncement(
        View.of(context),
        'Read ${plural(_visible(list).length, _noun, _nouns)}',
        Directionality.of(context),
      ),
    );
  }

  void _setFilter(String field, String? value) => unawaited(
    _edit(
      (setup) => _setup(
        setup,
        filters: [
          for (final filter in setup.filters)
            if (filter.field != field) filter,
          if (value != null) BridgeSourceFilter(field: field, value: value),
        ],
      ),
    ),
  );

  void _toggleColumn(String id) {
    final hidden = [..._hidden];
    if (!hidden.remove(id)) hidden.add(id);
    unawaited(_edit((setup) => _setup(setup, hidden: hidden)));
  }

  String get _noun => switch (_kind) {
    BridgeSourceList.pullRequests => 'pull request',
    BridgeSourceList.issues => 'issue',
    BridgeSourceList.branches => 'branch',
  };

  String get _nouns => switch (_kind) {
    BridgeSourceList.pullRequests => 'pull requests',
    BridgeSourceList.issues => 'issues',
    BridgeSourceList.branches => 'branches',
  };

  String get _listTitle => sourceListName(_kind);

  bool get _filtered =>
      _search.isNotEmpty || chipsOf(_filters, _values).isNotEmpty;

  List<RepositoryColumn> get _columns => columnsOf(_kind);

  List<RepositoryColumn> _shownColumns(double width) {
    bool kept(RepositoryColumn column) =>
        _narrowColumns.contains(column.id) || column.id == (_sort ?? 'updated');
    final shown = [
      for (final column in _columns)
        if (!_hidden.contains(column.id) && (_peek == null || kept(column)))
          column,
    ];
    var room = width - 2 * WsMetrics.space4 - _menuWidth - _titleRoom;
    for (final column in shown) {
      room -= column.width;
    }
    for (final column in shown.reversed.toList()) {
      if (room >= 0) break;
      if (_narrowColumns.contains(column.id)) continue;
      shown.remove(column);
      room += column.width;
    }
    return shown;
  }

  List<RepositoryRow> _visible(RepositoryList list) {
    final sort = _sort;
    if (sort == null) return list.rows;
    if (_pullRequestSort case final by?) return _ranked(list.rows, by);
    return [...list.rows]..sort((a, b) => compareRows(sort, a, b));
  }

  PullRequestSort? get _pullRequestSort =>
      _kind == BridgeSourceList.pullRequests
      ? PullRequestSort.named(_sort)
      : null;

  List<RepositoryRow> _ranked(List<RepositoryRow> rows, PullRequestSort by) {
    final pulls = {
      for (final row in rows)
        if (row is PullRequestRow) row.summary: row,
    };
    final groups = by == PullRequestSort.blocked
        ? groupPullRequests([...pulls.keys])
        : {
            PullRequestGroup.others: [...pulls.keys],
          };
    return [
      for (final MapEntry(key: group, value: held) in groups.entries)
        for (final pull in sortPullRequests(
          held,
          by,
          size: _sizes.of,
          group: group,
        ))
          pulls[pull]!,
    ];
  }

  void _measure() {
    final list = _list;
    final checkout = list?.checkout;
    if (list == null || checkout == null) return;
    if (_pullRequestSort?.measures != true) return;
    unawaited(
      _sizes.read(checkout.git, [
        for (final row in list.rows)
          if (row is PullRequestRow) row.summary,
      ], project: checkout.root),
    );
  }

  RepositoryRow? _moveFocus(int by, RepositoryList list) {
    final rows = _visible(list);
    if (rows.isEmpty) return null;
    final at = (rows.indexWhere((row) => row.key == _focusKey) + by).clamp(
      0,
      rows.length - 1,
    );
    setState(() => _focusKey = rows[at].key);
    if (_scroll.hasClients) {
      final top = at * _rowHeight;
      final position = _scroll.position;
      if (top < position.pixels) {
        _scroll.jumpTo(top);
      } else if (top + _rowHeight >
          position.pixels + position.viewportDimension) {
        _scroll.jumpTo(top + _rowHeight - position.viewportDimension);
      }
    }
    return rows[at];
  }

  void _focus(String key) {
    setState(() => _focusKey = key);
    _grid.requestFocus();
  }

  void _move(int by, RepositoryList list) {
    final row = _moveFocus(by, list);
    if (row != null && _peek != null) _setPeek(row);
  }

  void _focusedRow(RepositoryList list, void Function(RepositoryRow) act) {
    for (final row in _visible(list)) {
      if (row.key == _focusKey) act(row);
    }
  }

  void _tap(RepositoryRow row) {
    _focus(row.key);
    if (HardwareKeyboard.instance.isMetaPressed) {
      _openOnGitHub(row);
    } else {
      _open(row);
    }
  }

  void _open(RepositoryRow row) {
    if (peekRowOf(row) != null) {
      _setPeek(row);
      return;
    }
    _setPeek(null);
    WidgetsBinding.instance.addPostFrameCallback(
      (_) => _menu.currentState?.show(),
    );
  }

  void _openOnGitHub(RepositoryRow row) {
    if (row.url.isNotEmpty) unawaited(openInBrowser(widget.session, row.url));
  }

  void _setPeek(RepositoryRow? row) {
    final repository = _source?.repository;
    final shown = row == null || repository == null ? null : peekRowOf(row);
    final checkout = repository == null || shown == null
        ? null
        : switch (_list?.checkout) {
            final known? => Future.value(known),
            null => _reads.checkout(repository, _environment),
          };
    setState(() {
      _peek = shown;
      _peekCheckout = checkout;
      if (shown == null) _expanded = false;
    });
  }

  void _closePeek() {
    _setPeek(null);
    _grid.requestFocus();
  }

  void _toggleFocus() {
    if (!_grid.hasPrimaryFocus) {
      _grid.requestFocus();
    } else if (_peek != null) {
      _peekFocus.requestFocus();
    }
  }

  void _openMenu() => _menu.currentState?.show();

  KeyEventResult _gridKey(KeyEvent event) {
    final list = _list;
    if (!_grid.hasPrimaryFocus || list == null) return KeyEventResult.ignored;
    final keys = <SingleActivator, VoidCallback>{
      const SingleActivator(LogicalKeyboardKey.arrowDown): () => _move(1, list),
      const SingleActivator(LogicalKeyboardKey.arrowUp): () => _move(-1, list),
      const SingleActivator(LogicalKeyboardKey.enter): () =>
          _focusedRow(list, _open),
      const SingleActivator(LogicalKeyboardKey.enter, meta: true): () =>
          _focusedRow(list, _openOnGitHub),
      if (_peek != null)
        const SingleActivator(LogicalKeyboardKey.escape): _closePeek,
      const SingleActivator(LogicalKeyboardKey.f10, shift: true): _openMenu,
      const SingleActivator(LogicalKeyboardKey.contextMenu): _openMenu,
    };
    for (final MapEntry(key: activator, value: run) in keys.entries) {
      if (activator.accepts(event, HardwareKeyboard.instance)) {
        run();
        return KeyEventResult.handled;
      }
    }
    return KeyEventResult.ignored;
  }

  Widget _peekPanel(
    SessionState session,
    RepositoryRow row,
    Future<RepositoryCheckout?> checkout, {
    required bool expanded,
  }) {
    final panel = RepositoryPeek(
      key: ValueKey('peek ${row.key}'),
      focusNode: _peekFocus,
      state: session,
      row: row,
      checkout: checkout,
      expanded: expanded,
      onExpand: () => setState(() => _expanded = !_expanded),
      onClose: _closePeek,
    );
    return expanded
        ? Expanded(child: panel)
        : SizedBox(width: RightPanel.defaultWidth, child: panel);
  }

  Widget _menuSlot(
    BuildContext context,
    RepositoryRow row,
    BridgeSourceRepository repository,
  ) {
    return SizedBox(
      width: _menuWidth,
      child: ValueListenableBuilder<String?>(
        valueListenable: _hover,
        builder: (context, hovered, _) {
          if (hovered != row.key && row.key != _focusKey) {
            return const SizedBox.shrink();
          }
          return KeyedSubtree(
            key: Key('row menu ${row.key}'),
            child: MenuButton<VoidCallback>(
              key: row.key == _focusKey ? _menu : null,
              icon: LucideIcons.ellipsis,
              tooltip: 'More',
              semanticsLabel: 'More actions for ${row.title}',
              end: true,
              width: 240,
              onSelected: (run) => run(),
              entries: (choose) => RepositoryActions(
                state: widget.session,
                reads: _reads,
                repository: repository,
                environment: _environment,
              ).entries(context, row, choose),
            ),
          );
        },
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final source = _source;
    final list = _list;
    if (source == null || source.repository == null) {
      return const SizedBox.shrink();
    }
    final repository = source.repository!;
    final tab = _tab;
    final notice = list == null
        ? null
        : repositoryNoticeOf(
            ws,
            list,
            host: _reads.hostName(_environment),
            nouns: _nouns,
            other: _checkoutHosts
                ?.where((other) => other.environment != _environment)
                .firstOrNull,
            onRetry: _askRefresh,
            onReadThrough: (other) => unawaited(
              widget.state.setReadThrough(
                widget.open.source!,
                other.environment,
              ),
            ),
            onChangeRepository: widget.onChangeRepository,
            onRemoveSource: widget.onRemoveSource,
          );
    final session = widget.session;
    final peek = _peek;
    final checkout = _peekCheckout;
    final peekPanel = peek == null || checkout == null
        ? null
        : _peekPanel(session, peek, checkout, expanded: _expanded);
    final expanded = _expanded && peekPanel != null;
    final page = CallbackShortcuts(
      bindings: {
        const SingleActivator(LogicalKeyboardKey.keyR, meta: true): _askRefresh,
        const SingleActivator(LogicalKeyboardKey.f6): _toggleFocus,
      },
      child: Focus(
        focusNode: _grid,
        onKeyEvent: (_, event) => _gridKey(event),
        child: ColoredBox(
          color: ws.card,
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              _header(ws, source.name),
              Expanded(
                child: Row(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    if (!expanded)
                      Expanded(
                        child: Column(
                          key: const Key('repository list'),
                          crossAxisAlignment: CrossAxisAlignment.stretch,
                          children: [
                            _titleBlock(context, ws, repository),
                            if (tab != null)
                              RepositoryTabStrip(
                                tabs: _tabs,
                                selected: tab,
                                savedViews: _savedViews,
                                onSelect: _select,
                                onRename: _renameTab,
                                onCopyLink: _copyLink,
                                onDelete: _deleteTab,
                                onMove: _moveTab,
                                onAddView: (view) => unawaited(_addView(view)),
                              ),
                            RepositoryToolbar(
                              kind: _kind,
                              nouns: _nouns,
                              list: list,
                              filters: _filters,
                              values: _values,
                              columns: _columns,
                              sort: _sort,
                              hidden: _hidden,
                              onSearch: _searchFor,
                              onFilter: _setFilter,
                              onSort: (sort) => unawaited(
                                _edit(
                                  (setup) => _setup(setup, sort: () => sort),
                                ),
                              ),
                              onToggleColumn: _toggleColumn,
                              onRefresh: _askRefresh,
                            ),
                            if (notice != null)
                              Padding(
                                padding: const EdgeInsets.fromLTRB(
                                  WsMetrics.space4,
                                  WsMetrics.space2,
                                  WsMetrics.space4,
                                  0,
                                ),
                                child: notice,
                              ),
                            Expanded(
                              child: list == null
                                  ? const SizedBox.shrink()
                                  : _body(context, ws, repository, list),
                            ),
                            if (list != null && list.hasMore)
                              Padding(
                                padding: const EdgeInsets.all(WsMetrics.space4),
                                child: Align(
                                  alignment: Alignment.centerLeft,
                                  child: SecondaryButton(
                                    label: 'Load more $_nouns',
                                    onPressed: list.loading
                                        ? null
                                        : () => list.loadMore(),
                                    disabledReason: 'Loading…',
                                  ),
                                ),
                              ),
                          ],
                        ),
                      ),
                    ?peekPanel,
                  ],
                ),
              ),
            ],
          ),
        ),
      ),
    );
    return Actions(
      actions: {
        if (peek != null)
          SwitchPartIntent: CallbackAction<SwitchPartIntent>(
            onInvoke: (_) => _toggleFocus(),
          ),
      },
      child: page,
    );
  }

  Widget _header(WsPalette ws, String sourceName) => Container(
    height: WsMetrics.rowHeader,
    padding: const EdgeInsets.only(
      left: WsMetrics.space7,
      right: WsMetrics.space4,
    ),
    child: Row(
      children: [
        Text(sourceName, style: TextStyle(color: ws.textMuted)),
        Padding(
          padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space2),
          child: Text('›', style: TextStyle(color: ws.textMuted)),
        ),
        Text(
          _listTitle,
          style: TextStyle(color: ws.text, fontWeight: WsMetrics.fwMedium),
        ),
      ],
    ),
  );

  Widget _titleBlock(
    BuildContext context,
    WsPalette ws,
    BridgeSourceRepository repository,
  ) {
    final host = _reads.hostName(_environment);
    return Padding(
      padding: const EdgeInsets.fromLTRB(
        WsMetrics.space7,
        WsMetrics.space2,
        WsMetrics.space4,
        WsMetrics.space2,
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Semantics(
            header: true,
            container: true,
            label: _listTitle,
            excludeSemantics: true,
            child: Text(
              _listTitle,
              style: Theme.of(context).textTheme.displaySmall,
            ),
          ),
          Text(
            '${repository.owner}/${repository.name} on GitHub · read through $host',
            style: compactStyle(ws.textMuted),
          ),
        ],
      ),
    );
  }

  void _copyLink(BridgeSourceTab tab) => unawaited(
    writeClipboard(
      '[${tab.name}](${sourceLinkOf(widget.open.source!, tab.list, tab.id)})',
    ),
  );

  void _renameTab(BridgeSourceTab tab, String name) => unawaited(
    _tabWrite(
      'rename',
      () => widget.state.workspace.updateSourceTab(
        sourceId: widget.open.source!,
        tabId: tab.id,
        name: name,
        tabSetup: tab.setup,
      ),
    ),
  );

  void _deleteTab(BridgeSourceTab tab) {
    final at = _tabs.indexOf(tab);
    final next = at > 0 ? _tabs[at - 1] : _tabs.elementAtOrNull(at + 1);
    unawaited(
      _tabWrite(
        'delete',
        () => widget.state.workspace.removeSourceTab(
          sourceId: widget.open.source!,
          tabId: tab.id,
        ),
        select: identical(tab, _tab) ? next : null,
      ),
    );
  }

  void _moveTab(String moved, String? after) => unawaited(
    _tabWrite(
      'move',
      () => widget.state.workspace.moveSourceTab(
        sourceId: widget.open.source!,
        tabId: moved,
        after: after,
      ),
    ),
  );

  Future<void> _tabWrite(
    String verb,
    Future<void> Function() write, {
    BridgeSourceTab? select,
  }) async {
    try {
      await write();
    } on Object catch (error) {
      widget.state.report('Liquid did not $verb this View tab: $error');
      return;
    }
    if (select != null) return _reloadTabs(select.id);
    final all = await widget.state.workspace.sourceTabs(
      sourceId: widget.open.source!,
    );
    if (!mounted) return;
    final tabs = [
      for (final tab in all)
        if (tab.list == _kind) tab,
    ];
    setState(() {
      _tabs = tabs;
      _tab = tabs.byId(_tab?.id) ?? _tab;
    });
  }

  void _searchFor(String text) {
    _searchDelay?.cancel();
    _searchDelay = Timer(const Duration(milliseconds: 300), () {
      if (!mounted) return;
      _search = text.trim();
      _refresh();
      setState(() {});
    });
  }

  Widget _body(
    BuildContext context,
    WsPalette ws,
    BridgeSourceRepository repository,
    RepositoryList list,
  ) => LayoutBuilder(
    builder: (context, box) =>
        _table(context, ws, repository, list, _shownColumns(box.maxWidth)),
  );

  Widget _table(
    BuildContext context,
    WsPalette ws,
    BridgeSourceRepository repository,
    RepositoryList list,
    List<RepositoryColumn> columns,
  ) {
    final rows = _visible(list);
    final now = DateTime.now();
    final header = Container(
      height: 30,
      padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space4),
      decoration: ruledBox(ws),
      child: Row(
        children: [
          for (final column in columns)
            _cell(
              column,
              Text(
                column.label,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: compactStyle(ws.textFaint),
              ),
            ),
          const SizedBox(width: _menuWidth),
        ],
      ),
    );
    final empty = rows.isEmpty && !list.loading && list.problem == null;
    return FocusTraversalGroup(
      policy: OrderedTraversalPolicy(),
      child: Stack(
        children: [
          Semantics(
            container: true,
            explicitChildNodes: true,
            sortKey: const OrdinalSortKey(1),
            label: [
              _listTitle,
              ?_tab?.name,
              plural(rows.length, 'row'),
              if (list.refreshedAt case final at?)
                'refreshed ${spokenAgo(at, now)}',
            ].join(', '),
            child: Column(
              children: [
                header,
                Expanded(
                  child: empty
                      ? Center(
                          child: Text(
                            _filtered ? 'No results' : 'No $_nouns yet.',
                            style: TextStyle(color: ws.textMuted),
                          ),
                        )
                      : ListView.builder(
                          controller: _scroll,
                          itemExtent: _rowHeight,
                          itemCount: rows.length,
                          itemBuilder: (context, index) {
                            final row = rows[index];
                            final focused = row.key == _focusKey;
                            return Semantics(
                              container: true,
                              explicitChildNodes: true,
                              label: spokenRow(row, now),
                              child: MouseRegion(
                                onEnter: (_) => _hover.value = row.key,
                                onExit: (_) => _hover.value = null,
                                child: InkWell(
                                  key: Key('row ${row.key}'),
                                  onTap: () => _tap(row),
                                  child: Container(
                                    padding: const EdgeInsets.symmetric(
                                      horizontal: WsMetrics.space4,
                                    ),
                                    color: focused ? ws.selected : null,
                                    child: Row(
                                      children: [
                                        for (final column in columns)
                                          _cell(
                                            column,
                                            MergeSemantics(
                                              child: Semantics(
                                                label: column.label,
                                                child: repositoryCell(
                                                  context,
                                                  row,
                                                  column.id,
                                                  threads: _threads,
                                                  issueThreads: list.threadsOf,
                                                  now: now,
                                                ),
                                              ),
                                            ),
                                          ),
                                        _menuSlot(context, row, repository),
                                      ],
                                    ),
                                  ),
                                ),
                              ),
                            );
                          },
                        ),
                ),
              ],
            ),
          ),
          if (list.waitingCount > 0)
            Positioned(
              top: 34,
              left: 0,
              right: 0,
              child: FocusTraversalOrder(
                order: const NumericFocusOrder(0),
                child: NewRowsNotice(
                  text: plural(list.waitingCount, 'new $_noun', 'new $_nouns'),
                  onShow: list.showWaiting,
                ),
              ),
            ),
        ],
      ),
    );
  }

  Widget _cell(RepositoryColumn column, Widget child) => column.width == 0
      ? Expanded(
          child: Align(alignment: Alignment.centerLeft, child: child),
        )
      : SizedBox(
          width: column.width,
          child: Align(alignment: Alignment.centerLeft, child: child),
        );
}
