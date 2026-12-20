import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter/semantics.dart';

import '../agent/session_menus.dart';
import '../agent/issue_views.dart';
import '../controls.dart';
import '../diff/diff_panel.dart';
import '../format.dart';
import '../rust/api/git.dart';
import '../menu.dart';
import '../rust/api/session.dart';
import '../rust/api/source.dart';
import '../session/backend.dart';
import '../session/github_remote.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'paste.dart' show writeClipboard;
import 'repository_columns.dart';
import 'repository_menus.dart';
import 'repository_peek.dart';
import 'repository_reads.dart';
import 'repository_rows.dart';
import 'repository_source_actions.dart';
import 'section/section_links.dart' show sourceLinkOf;
import 'table_query.dart';
import 'workspace_state.dart';

class RepositoryListPage extends StatefulWidget {
  const RepositoryListPage({
    super.key,
    required this.state,
    required this.open,
    this.session,
    this.reads,
    this.onOpenRow,
    this.onChangeRepository,
    this.onRemoveSource,
  });

  final WorkspaceState state;
  final OpenPage open;
  final SessionState? session;
  final RepositoryReads? reads;

  final ValueChanged<RepositoryRow>? onOpenRow;
  final VoidCallback? onChangeRepository;
  final VoidCallback? onRemoveSource;

  @override
  State<RepositoryListPage> createState() => _RepositoryListPageState();
}

const _rowHeight = 34.0;
const _menuWidth = 32.0;
const _unwired = 'Not available here yet';
const _narrowColumns = {'title', 'number'};

const _scopeFields = {'state', 'involvement'};

typedef _FilterSection = ({
  String field,
  String title,
  List<(String value, String label)> choices,
});

BridgeSourceTabSetup _withFilters(
  BridgeSourceTabSetup setup,
  List<BridgeSourceFilter> filters,
) => BridgeSourceTabSetup(
  filters: filters,
  sort: setup.sort,
  hidden: setup.hidden,
  order: setup.order,
);

BridgeSourceTabSetup _withSort(BridgeSourceTabSetup setup, String? sort) =>
    BridgeSourceTabSetup(
      filters: setup.filters,
      sort: sort,
      hidden: setup.hidden,
      order: setup.order,
    );

BridgeSourceTabSetup _withHidden(
  BridgeSourceTabSetup setup,
  List<String> hidden,
) => BridgeSourceTabSetup(
  filters: setup.filters,
  sort: setup.sort,
  hidden: hidden,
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

  BridgeSource? _source;
  String? _environment;
  List<CheckoutHost>? _checkoutHosts;
  late final StreamSubscription<String> _rereads;
  String? _renaming;
  final _name = TextEditingController();
  final _nameFocus = FocusNode(debugLabel: 'View tab name');

  BridgeSourceList get _kind => widget.open.list!;

  String? get _sort => _tab?.setup.sort;

  Set<String> get _hidden => {...?_tab?.setup.hidden};

  List<_FilterSection> get _filters => switch (_kind) {
    BridgeSourceList.pullRequests => const [
      (
        field: 'draft',
        title: 'Draft',
        choices: [('only', 'Drafts only'), ('hide', 'Hide drafts')],
      ),
      (
        field: 'review',
        title: 'Review',
        choices: [
          ('approved', 'Approved'),
          ('changes-requested', 'Changes requested'),
          ('review-required', 'Review required'),
          ('none', 'No reviews'),
        ],
      ),
      (
        field: 'checks',
        title: 'Checks',
        choices: [('passing', 'Passing'), ('failing', 'Failing')],
      ),
    ],
    BridgeSourceList.issues => [
      (
        field: 'state',
        title: 'State',
        choices: [('open', 'Open'), ('closed', 'Closed'), ('all', 'All')],
      ),
      (
        field: 'involvement',
        title: 'Involvement',
        choices: [
          ('all', 'Everyone'),
          ('assigned', 'Assigned to me'),
          ('authored', 'Opened by me'),
          ('mentioned', 'Mentioning me'),
        ],
      ),
      (
        field: 'labels',
        title: 'Labels',
        choices: [
          for (final label in _loaded((issue) => issue.labels)) (label, label),
        ],
      ),
      (
        field: 'assignee',
        title: 'Assignee',
        choices: [
          for (final name in _loaded((issue) => issue.assignees)) (name, name),
        ],
      ),
    ],
    BridgeSourceList.branches => const [],
  };

  List<String> _loaded(List<String> Function(BridgeIssueSummary issue) of) {
    final values = <String>{
      for (final row in _list?.rows ?? const <RepositoryRow>[])
        if (row case IssueRow(:final summary)) ...of(summary),
    };
    return values.toList()..sort();
  }

  String? _valueOf(String field) => _tab?.setup.filters
      .where((filter) => filter.field == field)
      .firstOrNull
      ?.value;

  String _labelOf(String field, String value) =>
      _filters
          .where((section) => section.field == field)
          .firstOrNull
          ?.choices
          .where((choice) => choice.$1 == value)
          .firstOrNull
          ?.$2 ??
      value;

  Map<String, String> get _chips => {
    for (final section in _filters)
      if (!_scopeFields.contains(section.field) &&
          _valueOf(section.field) != null)
        section.field: _valueOf(section.field)!,
  };

  @override
  void initState() {
    super.initState();
    _reads = widget.reads ?? SessionRepositoryReads(widget.session!);
    widget.state.sources(widget.open.area).addListener(_sourcesChanged);
    _rereads = widget.state.rereads.listen((source) {
      if (source == widget.open.source) unawaited(_reread());
    });
    _nameFocus.addListener(() {
      if (!_nameFocus.hasFocus) _finishRename();
    });
    unawaited(_load());
  }

  @override
  void dispose() {
    _name.dispose();
    _nameFocus.dispose();
    widget.state.sources(widget.open.area).removeListener(_sourcesChanged);
    unawaited(_rereads.cancel());
    _list?.watch(false);
    _list?.removeListener(_changed);
    _searchDelay?.cancel();
    _grid.dispose();
    _peekFocus.dispose();
    _hover.dispose();
    _scroll.dispose();
    super.dispose();
  }

  Future<void> _load() async {
    final sourceId = widget.open.source!;
    final sources = await widget.state.workspace.sources(
      area: widget.open.area,
    );
    final readThrough = await widget.state.workspace.readThrough(
      sourceId: sourceId,
    );
    final environment = readThrough ?? _reads.threadsEnvironment;
    final threads = await _reads.threads(environment);
    if (!mounted) return;
    setState(() {
      _source = sources.where((source) => source.id == sourceId).firstOrNull;
      _environment = environment;
      _threads = threads;
      _checkoutHosts = null;
    });
    unawaited(_followRename());
    await _reloadTabs(null);
    if (widget.open.peek case final row? when mounted) _showFound(row);
  }

  @override
  void didUpdateWidget(RepositoryListPage old) {
    super.didUpdateWidget(old);
    final want = widget.open.tab;
    if (want != null && !identical(widget.open, old.open) && want != _tab?.id) {
      if (_tabs.where((tab) => tab.id == want).firstOrNull case final tab?) {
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
    final list = _list;
    final renamed = _source;
    if (list != null && renamed != null && mounted) _bind(list, renamed);
  }

  Future<void> _reloadTabs(String? select) async {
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
    _select(tabs.where((tab) => tab.id == want).firstOrNull ?? tabs.first);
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
    await _reloadTabs(tab.id);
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
    setState(() {
      _tab = tab;
      _list = list;
      _peek = null;
      _peekCheckout = null;
      _expanded = false;
    });
    _refresh();
  }

  void _bind(RepositoryList list, BridgeSource source) => list.bind(
    reads: _reads,
    repository: source.repository!,
    environment: _environment,
    onNotFound: () => widget.state.repositoryLists.forget(source.id),
  );

  Future<void> _reloadSource() async {
    final sources = await widget.state.workspace.sources(
      area: widget.open.area,
    );
    if (!mounted) return;
    setState(() {
      _source = sources
          .where((source) => source.id == widget.open.source)
          .firstOrNull;
    });
  }

  void _changed() {
    if (!mounted) return;
    setState(() {});
    final problem = _list?.problem;
    final session = widget.session;
    final repository = _source?.repository;
    if (_checkoutHosts == null &&
        session != null &&
        repository != null &&
        (problem == RepositoryProblem.unreachable ||
            problem == RepositoryProblem.noCheckout)) {
      _checkoutHosts = const [];
      unawaited(
        checkoutHostsOf(session, repository).then((hosts) {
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
    final after = widget.state
        .sources(widget.open.area)
        .value
        .where((source) => source.id == widget.open.source)
        .firstOrNull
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
        view: _kind,
        name: view.name,
        tabSetup: sourceTabSetupOf(view.filters),
      );
      await _load();
      final added = _tabs.where((tab) => tab.id == id).firstOrNull;
      if (added != null && mounted) _select(added);
    } on Object catch (error) {
      widget.state.report('Liquid did not add this View tab: $error');
    }
  }

  RepositoryQuery _query() => RepositoryQuery(
    list: _kind,
    filters: {
      for (final filter in _tab?.setup.filters ?? const <BridgeSourceFilter>[])
        filter.field: filter.value,
    },
    search: _search,
  );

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
      (setup) => _withFilters(setup, [
        for (final filter in setup.filters)
          if (filter.field != field) filter,
        if (value != null) BridgeSourceFilter(field: field, value: value),
      ]),
    ),
  );

  void _toggleColumn(String id) {
    final hidden = [..._hidden];
    if (!hidden.remove(id)) hidden.add(id);
    unawaited(_edit((setup) => _withHidden(setup, hidden)));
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

  String get _listTitle => switch (_kind) {
    BridgeSourceList.pullRequests => 'Pull requests',
    BridgeSourceList.issues => 'Issues',
    BridgeSourceList.branches => 'Branches',
  };

  bool get _filtered => _search.isNotEmpty || _chips.isNotEmpty;

  List<RepositoryColumn> get _columns => columnsOf(_kind);

  List<RepositoryColumn> _shownColumns({required bool narrow}) => [
    for (final column in _columns)
      if (!_hidden.contains(column.id) &&
          (!narrow ||
              _narrowColumns.contains(column.id) ||
              column.id == (_sort ?? 'updated')))
        column,
  ];

  List<RepositoryRow> _visible(RepositoryList list) {
    final sort = _sort;
    if (sort == null) return list.rows;
    return [...list.rows]..sort((a, b) => compareRows(sort, a, b));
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

  void _focusedRow(RepositoryList? list, void Function(RepositoryRow) act) {
    if (!_grid.hasPrimaryFocus || list == null) return;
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
    widget.onOpenRow?.call(row);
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
    final session = widget.session;
    if (session == null || row.url.isEmpty) return;
    unawaited(openInBrowser(session, row.url));
  }

  void _setPeek(RepositoryRow? row) {
    final repository = _source?.repository;
    final shown = row == null || repository == null ? null : peekRowOf(row);
    final checkout = repository != null && shown != null
        ? _reads.checkout(repository, _environment)
        : null;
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

  void _openMenu() {
    if (_grid.hasPrimaryFocus) _menu.currentState?.show();
  }

  Widget _peekPanel(
    SessionState session,
    RepositoryRow row,
    Future<RepositoryCheckout?> checkout, {
    required bool expanded,
  }) {
    final panel = Focus(
      focusNode: _peekFocus,
      child: RepositoryPeek(
        key: ValueKey('peek ${row.key}'),
        state: session,
        row: row,
        checkout: checkout,
        expanded: expanded,
        onExpand: () => setState(() => _expanded = !_expanded),
        onClose: _closePeek,
      ),
    );
    return expanded
        ? Expanded(child: panel)
        : SizedBox(width: DiffPanel.defaultWidth, child: panel);
  }

  Widget _menuSlot(
    BuildContext context,
    RepositoryRow row,
    BridgeSourceRepository repository,
  ) {
    final session = widget.session;
    return SizedBox(
      width: _menuWidth,
      child: session == null
          ? null
          : ValueListenableBuilder<String?>(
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
                      state: session,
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
    final notice = list == null ? null : _problemNotice(ws, list);
    final session = widget.session;
    final peek = _peek;
    final checkout = _peekCheckout;
    final peekPanel = peek == null || session == null || checkout == null
        ? null
        : _peekPanel(session, peek, checkout, expanded: _expanded);
    final expanded = _expanded && peekPanel != null;
    return CallbackShortcuts(
      bindings: {
        const SingleActivator(LogicalKeyboardKey.keyR, meta: true): _askRefresh,
        const SingleActivator(LogicalKeyboardKey.arrowDown): () {
          if (_grid.hasPrimaryFocus && list != null) _move(1, list);
        },
        const SingleActivator(LogicalKeyboardKey.arrowUp): () {
          if (_grid.hasPrimaryFocus && list != null) _move(-1, list);
        },
        const SingleActivator(LogicalKeyboardKey.enter): () =>
            _focusedRow(list, _open),
        const SingleActivator(LogicalKeyboardKey.enter, meta: true): () =>
            _focusedRow(list, _openOnGitHub),
        const SingleActivator(LogicalKeyboardKey.escape): () {
          if (_peek != null) _closePeek();
        },
        const SingleActivator(LogicalKeyboardKey.f6): _toggleFocus,
        const SingleActivator(LogicalKeyboardKey.f10, shift: true): _openMenu,
        const SingleActivator(LogicalKeyboardKey.contextMenu): _openMenu,
      },
      child: Focus(
        focusNode: _grid,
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
                            if (tab != null) _tabStrip(ws),
                            _toolbar(ws, list),
                            if (_chips.isNotEmpty) _chipRow(ws),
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
            style: TextStyle(
              color: ws.textMuted,
              fontSize: WsMetrics.fsCompact,
            ),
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

  void _startRename(BridgeSourceTab tab) {
    setState(() => _renaming = tab.id);
    _name.value = TextEditingValue(
      text: tab.name,
      selection: TextSelection(baseOffset: 0, extentOffset: tab.name.length),
    );
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _nameFocus.requestFocus();
    });
  }

  void _finishRename({bool keep = true}) {
    final id = _renaming;
    if (id == null) return;
    setState(() => _renaming = null);
    final name = _name.text.trim();
    final tab = _tabs.where((shown) => shown.id == id).firstOrNull;
    if (!keep || name.isEmpty || tab == null || name == tab.name) return;
    unawaited(
      _tabWrite(
        'rename',
        () => widget.state.workspace.updateSourceTab(
          sourceId: widget.open.source!,
          tabId: id,
          name: name,
          tabSetup: tab.setup,
        ),
      ),
    );
  }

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

  void _dropTab(BridgeSourceTab moved, BridgeSourceTab onto) {
    if (moved.id == onto.id) return;
    final from = _tabs.indexWhere((tab) => tab.id == moved.id);
    final to = _tabs.indexWhere((tab) => tab.id == onto.id);
    if (from < 0 || to < 0) return;
    final rest = [
      for (final tab in _tabs)
        if (tab.id != moved.id) tab.id,
    ];
    final at = rest.indexOf(onto.id) + (from < to ? 1 : 0);
    unawaited(
      _tabWrite(
        'move',
        () => widget.state.workspace.moveSourceTab(
          sourceId: widget.open.source!,
          tabId: moved.id,
          after: at == 0 ? null : rest[at - 1],
        ),
      ),
    );
  }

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
      _tab = tabs.where((tab) => tab.id == _tab?.id).firstOrNull ?? _tab;
    });
  }

  Widget _viewTab(WsPalette ws, int index, BridgeSourceTab tab) {
    final on = identical(tab, _tab);
    final renaming = _renaming == tab.id;
    return QueryAnchor(
      anchor: (toggle, open) {
        void activate() {
          if (renaming) return;
          if (on) {
            toggle();
          } else {
            _select(tab);
          }
        }

        final shown = Container(
          alignment: Alignment.center,
          padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space3),
          decoration: BoxDecoration(
            color: open ? ws.hover : null,
            border: Border(
              bottom: BorderSide(
                width: 2,
                color: on ? ws.accent : Colors.transparent,
              ),
            ),
          ),
          child: renaming
              ? SizedBox(
                  width: 120,
                  child: CallbackShortcuts(
                    bindings: {
                      const SingleActivator(LogicalKeyboardKey.escape): () =>
                          _finishRename(keep: false),
                    },
                    child: TextField(
                      key: const Key('view name'),
                      controller: _name,
                      focusNode: _nameFocus,
                      onSubmitted: (_) => _finishRename(),
                      style: TextStyle(color: ws.text),
                      decoration: const InputDecoration.collapsed(hintText: ''),
                    ),
                  ),
                )
              : Text(
                  tab.name,
                  style: TextStyle(
                    color: on ? ws.text : ws.textMuted,
                    fontWeight: on ? WsMetrics.fwMedium : null,
                  ),
                ),
        );
        return DragTarget<BridgeSourceTab>(
          onAcceptWithDetails: (dropped) => _dropTab(dropped.data, tab),
          builder: (context, _, _) => Draggable<BridgeSourceTab>(
            data: tab,
            axis: Axis.horizontal,
            feedback: Material(color: Colors.transparent, child: shown),
            childWhenDragging: Opacity(opacity: 0.4, child: shown),
            child: Semantics(
              label:
                  '${tab.name}, View tab ${index + 1} of ${_tabs.length}${on ? ', selected' : ''}',
              button: true,
              selected: on,
              excludeSemantics: !renaming,
              onTap: activate,
              child: GestureDetector(
                onSecondaryTap: () {
                  if (!on) _select(tab);
                  toggle();
                },
                child: InkWell(
                  key: Key('view ${tab.id}'),
                  onTap: activate,
                  child: shown,
                ),
              ),
            ),
          ),
        );
      },
      menu: (close) => ChoiceMenu(
        onClose: close,
        sections: [
          (
            label: null,
            choices: [
              (
                icon: LucideIcons.pencil,
                label: 'Rename',
                checked: false,
                onTap: () => _startRename(tab),
              ),
              (
                icon: LucideIcons.link,
                label: 'Copy link',
                checked: false,
                onTap: () => _copyLink(tab),
              ),
            ],
          ),
          if (_tabs.length > 1)
            (
              label: null,
              choices: [
                (
                  icon: LucideIcons.trash,
                  label: 'Delete tab',
                  checked: false,
                  onTap: () => _deleteTab(tab),
                ),
              ],
            ),
        ],
      ),
    );
  }

  Widget _tabStrip(WsPalette ws) => Container(
    height: 34,
    padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space4),
    decoration: BoxDecoration(
      border: Border(bottom: BorderSide(color: ws.border)),
    ),
    child: ListView(
      scrollDirection: Axis.horizontal,
      children: [
        for (final (index, tab) in _tabs.indexed) _viewTab(ws, index, tab),
        if (_savedViews.isNotEmpty) _addViewButton(),
      ],
    ),
  );

  Widget _addViewButton() => QueryAnchor(
    anchor: (toggle, open) => LiquidIconButton(
      key: const Key('view add'),
      icon: LucideIcons.plus,
      tooltip: 'Add a View tab',
      onPressed: toggle,
    ),
    menu: (close) => ChoiceMenu(
      onClose: close,
      sections: [
        (
          label: 'Saved on this device',
          choices: [
            for (final view in _savedViews)
              (
                icon: LucideIcons.listFilter,
                label: view.name,
                checked: false,
                onTap: () => unawaited(_addView(view)),
              ),
          ],
        ),
      ],
    ),
  );

  Widget _toolbar(WsPalette ws, RepositoryList? list) => Padding(
    padding: const EdgeInsets.all(WsMetrics.space4),
    child: Wrap(
      spacing: WsMetrics.space2,
      runSpacing: WsMetrics.space2,
      crossAxisAlignment: WrapCrossAlignment.center,
      children: [
        SizedBox(
          width: 220,
          child: TextField(
            key: const Key('repository search'),
            onChanged: (text) {
              _searchDelay?.cancel();
              _searchDelay = Timer(const Duration(milliseconds: 300), () {
                if (!mounted) return;
                _search = text.trim();
                _refresh();
                setState(() {});
              });
            },
            style: TextStyle(fontSize: WsMetrics.fsProse, color: ws.text),
            decoration: InputDecoration.collapsed(
              hintText: 'Search $_nouns…',
              hintStyle: TextStyle(color: ws.textFaint),
            ),
          ),
        ),
        if (_filters.isNotEmpty)
          QueryAnchor(
            anchor: (toggle, open) => SecondaryButton(
              label: 'Filter',
              icon: LucideIcons.listFilter,
              onPressed: toggle,
            ),
            menu: (close) => ChoiceMenu(
              onClose: close,
              sections: [
                for (final section in _filters)
                  (
                    label: section.title,
                    choices: [
                      for (final (value, label) in section.choices)
                        (
                          icon: LucideIcons.circleDot,
                          label: label,
                          checked: _valueOf(section.field) == value,
                          onTap: () => _setFilter(
                            section.field,
                            _valueOf(section.field) == value &&
                                    !_scopeFields.contains(section.field)
                                ? null
                                : value,
                          ),
                        ),
                    ],
                  ),
              ],
            ),
          ),
        QueryAnchor(
          anchor: (toggle, open) => SecondaryButton(
            key: const Key('sort'),
            label: 'Sort',
            icon: LucideIcons.arrowUp,
            onPressed: toggle,
          ),
          menu: (close) => ChoiceMenu(
            onClose: close,
            sections: [
              (
                label: 'Sorts the loaded rows',
                choices: [
                  (
                    icon: LucideIcons.clock,
                    label: _kind == BridgeSourceList.branches
                        ? 'Default order'
                        : 'Recently updated',
                    checked: _sort == null,
                    onTap: () =>
                        unawaited(_edit((setup) => _withSort(setup, null))),
                  ),
                  for (final column in _columns)
                    if (column.sortable)
                      (
                        icon: LucideIcons.arrowUp,
                        label: column.id == 'number'
                            ? 'Number'
                            : '${column.label} A–Z',
                        checked: _sort == column.id,
                        onTap: () => unawaited(
                          _edit((setup) => _withSort(setup, column.id)),
                        ),
                      ),
                ],
              ),
            ],
          ),
        ),
        QueryAnchor(
          anchor: (toggle, open) => SecondaryButton(
            label: 'Columns',
            icon: LucideIcons.slidersHorizontal,
            onPressed: toggle,
          ),
          menu: (close) => ChoiceMenu(
            onClose: close,
            sections: [
              (
                label: 'Columns',
                choices: [
                  for (final column in _columns)
                    if (column.id != 'title')
                      (
                        icon: LucideIcons.list,
                        label: column.label,
                        checked: !_hidden.contains(column.id),
                        onTap: () => _toggleColumn(column.id),
                      ),
                ],
              ),
            ],
          ),
        ),
        LiquidIconButton(
          key: const Key('refresh'),
          icon: LucideIcons.refreshCw,
          tooltip: 'Refresh',
          spinning: list?.loading ?? false,
          onPressed: list == null || list.rateLimited ? null : _askRefresh,
          disabledReason: list == null ? 'Loading…' : 'GitHub’s rate limit is reached. Refresh is available again in a minute.',
        ),
      ],
    ),
  );

  Widget _chipRow(WsPalette ws) => Padding(
    padding: const EdgeInsets.fromLTRB(
      WsMetrics.space4,
      0,
      WsMetrics.space4,
      WsMetrics.space2,
    ),
    child: Wrap(
      spacing: WsMetrics.space2,
      children: [
        for (final chip in _chips.entries)
          QueryChip(
            label: _labelOf(chip.key, chip.value),
            onTap: () => _setFilter(chip.key, null),
          ),
      ],
    ),
  );

  Widget? _problemNotice(WsPalette ws, RepositoryList list) {
    final host = _reads.hostName(_environment);
    Widget notice(String text, [List<Widget> actions = const []]) => Semantics(
      key: const Key('repository notice'),
      liveRegion: true,
      container: true,
      child: WarningNotice(text, actions: actions),
    );
    final retry = SecondaryButton(label: 'Retry', onPressed: _askRefresh);
    final other = _checkoutHosts
        ?.where((other) => other.environment != _environment)
        .firstOrNull;
    final elsewhere = [
      if (other != null)
        SecondaryButton(
          label: 'Read through ${other.name}',
          onPressed: () => unawaited(
            widget.state.setReadThrough(widget.open.source!, other.environment),
          ),
        ),
      retry,
    ];
    final checkAgain = SecondaryButton(
      label: 'Check again',
      onPressed: _askRefresh,
    );
    return switch (list.problem) {
      null => null,
      RepositoryProblem.signedOut => notice(
        'GitHub is not signed in on $host. Sign in from a terminal there:',
        [
          SelectableText(
            'gh auth login',
            style: TextStyle(
              color: ws.warning,
              fontSize: WsMetrics.fsCompact,
              fontFamily: 'monospace',
            ),
          ),
          checkAgain,
        ],
      ),
      RepositoryProblem.unknownAuth => notice(
        'Can’t tell if GitHub is signed in on $host.',
        [checkAgain],
      ),
      RepositoryProblem.cliMissing => notice(
        'Install the GitHub CLI (gh) on $host',
        [checkAgain],
      ),
      RepositoryProblem.rateLimited => notice(
        'GitHub’s rate limit is reached on $host. Refresh is available again in a minute.',
      ),
      RepositoryProblem.notFound => notice('Not found or no access', [
        SecondaryButton(
          label: 'Change repository…',
          onPressed: widget.onChangeRepository,
          disabledReason: _unwired,
        ),
        SecondaryButton(
          label: 'Remove Source…',
          onPressed: widget.onRemoveSource,
          disabledReason: _unwired,
        ),
      ]),
      RepositoryProblem.unreachable => notice('Can’t reach $host.', elsewhere),
      RepositoryProblem.noCheckout => notice(
        'No checkout here. No project on $host has this repository as a remote.',
        elsewhere,
      ),
      RepositoryProblem.other => notice(
        list.problemText ?? 'GitHub could not list the $_nouns.',
        [retry],
      ),
    };
  }

  Widget _body(
    BuildContext context,
    WsPalette ws,
    BridgeSourceRepository repository,
    RepositoryList list,
  ) {
    final rows = _visible(list);
    final columns = _shownColumns(narrow: _peek != null);
    final now = DateTime.now();
    final header = Container(
      height: 30,
      padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space4),
      decoration: BoxDecoration(
        border: Border(bottom: BorderSide(color: ws.border)),
      ),
      child: Row(
        children: [
          for (final column in columns)
            _cell(
              column,
              Text(
                column.label,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(
                  color: ws.textFaint,
                  fontSize: WsMetrics.fsCompact,
                ),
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
                child: Center(
                  child: Semantics(
                    sortKey: const OrdinalSortKey(0),
                    liveRegion: true,
                    button: true,
                    label: plural(
                      list.waitingCount,
                      'new $_noun',
                      'new $_nouns',
                    ),
                    excludeSemantics: true,
                    onTap: list.showWaiting,
                    child: InkWell(
                      key: const Key('new rows'),
                      onTap: list.showWaiting,
                      borderRadius: BorderRadius.circular(WsMetrics.radius),
                      child: Container(
                        padding: const EdgeInsets.symmetric(
                          horizontal: WsMetrics.space3,
                          vertical: WsMetrics.space1,
                        ),
                        decoration: BoxDecoration(
                          color: ws.accent,
                          borderRadius: BorderRadius.circular(WsMetrics.radius),
                        ),
                        child: Text(
                          plural(
                            list.waitingCount,
                            'new $_noun',
                            'new $_nouns',
                          ),
                          style: TextStyle(
                            color: ws.onAccent,
                            fontSize: WsMetrics.fsCompact,
                          ),
                        ),
                      ),
                    ),
                  ),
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
