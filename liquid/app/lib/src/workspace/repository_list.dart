import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../agent/session_menus.dart';
import '../controls.dart';
import '../format.dart';
import '../menu.dart';
import '../rust/api/session.dart';
import '../rust/api/source.dart';
import '../session/backend.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'repository_columns.dart';
import 'repository_menus.dart';
import 'repository_peek.dart';
import 'repository_reads.dart';
import 'repository_rows.dart';
import 'table_query.dart';
import 'workspace_state.dart';

/// One list of a repository Source: its View tabs, the query on top of them
/// and the read-only grid. Rows stay in memory per device.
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

  /// Called with the focused row on ⏎; the peek is attached by its owner.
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

const _chipOptions = <(String, String, String)>[
  ('draft', 'only', 'Drafts only'),
  ('draft', 'hide', 'Hide drafts'),
  ('review', 'approved', 'Approved'),
  ('review', 'changes-requested', 'Changes requested'),
  ('review', 'review-required', 'Review required'),
  ('review', 'none', 'No reviews'),
  ('checks', 'passing', 'Passing'),
  ('checks', 'failing', 'Failing'),
];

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
  final _chips = <String, String>{};
  final _toggled = <String>{};
  String? _sort;
  String? _focusKey;
  RepositoryRow? _peek;
  Future<RepositoryCheckout?>? _peekCheckout;
  var _expanded = false;
  final _peekFocus = FocusNode(debugLabel: 'repository peek');
  final _menu = GlobalKey<MenuButtonState<VoidCallback>>();
  final _hover = ValueNotifier<String?>(null);

  BridgeSource? _source;

  BridgeSourceList get _kind => widget.open.list!;

  String? get _address => null;

  @override
  void initState() {
    super.initState();
    _reads = widget.reads ?? SessionRepositoryReads(widget.session!);
    unawaited(_load());
  }

  @override
  void dispose() {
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
    final all = await widget.state.workspace.sourceTabs(sourceId: sourceId);
    final threads = await _reads.threads(null);
    if (!mounted) return;
    final tabs = [
      for (final tab in all)
        if (tab.list == _kind) tab,
    ];
    setState(() {
      _source = sources.where((source) => source.id == sourceId).firstOrNull;
      _tabs = tabs.isEmpty ? [_allTab()] : tabs;
      _threads = threads;
    });
    _select(_tabs.first);
  }

  BridgeSourceTab _allTab() => BridgeSourceTab(
    id: 'all',
    list: _kind,
    name: 'All',
    setup: const BridgeSourceTabSetup(filters: [], hidden: [], order: []),
  );

  void _select(BridgeSourceTab tab) {
    final source = _source;
    final repository = source?.repository;
    if (source == null || repository == null) return;
    _list?.watch(false);
    _list?.removeListener(_changed);
    final list = widget.state.repositoryLists.of(
      '${source.id}/${_kind.name}/${tab.id}',
    );
    list.bind(
      reads: _reads,
      repository: repository,
      address: _address,
      follow: (to) async {
        await widget.state.workspace.followRepositoryRename(
          sourceId: source.id,
          repositoryTo: to,
        );
        widget.state.inform('Followed GitHub’s rename of the repository.');
        await _reloadSource();
      },
    );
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
    if (mounted) setState(() {});
  }

  RepositoryQuery _query() => RepositoryQuery(
    list: _kind,
    filters: {
      for (final filter in _tab?.setup.filters ?? const <BridgeSourceFilter>[])
        filter.field: filter.value,
      ..._chips,
    },
    search: _search,
  );

  void _refresh() {
    if (_list == null) return;
    unawaited(_list!.refresh(_query()));
  }

  void _setChip(String field, String? value) {
    setState(() {
      _chips.remove(field);
      if (value != null) _chips[field] = value;
    });
    _refresh();
  }

  String get _noun => switch (_kind) {
    BridgeSourceList.pullRequests => 'pull request',
    BridgeSourceList.issues => 'issue',
    BridgeSourceList.branches => 'branch',
  };

  String get _nouns => '${_noun}s';

  String get _listTitle => switch (_kind) {
    BridgeSourceList.pullRequests => 'Pull requests',
    BridgeSourceList.issues => 'Issues',
    BridgeSourceList.branches => 'Branches',
  };

  bool get _filtered => _search.isNotEmpty || _chips.isNotEmpty;

  List<RepositoryColumn> get _columns => [
    for (final column in columnsOf(_kind))
      (
        id: column.id,
        label: column.label,
        width: column.width,
        shown: column.shown != _toggled.contains(column.id),
        sortable: column.sortable,
      ),
  ];

  List<RepositoryColumn> _shownColumns({required bool narrow}) => [
    for (final column in _columns)
      if (column.shown &&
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
        ? _reads.checkout(repository, _address)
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
        : SizedBox(width: repositoryPeekWidth, child: panel);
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
                      address: _address,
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
        const SingleActivator(LogicalKeyboardKey.keyR, meta: true): _refresh,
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
    final host = _reads.hostName(null);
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
          Text(_listTitle, style: Theme.of(context).textTheme.displaySmall),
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

  Widget _tabStrip(WsPalette ws) => Container(
    height: 34,
    padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space4),
    decoration: BoxDecoration(
      border: Border(bottom: BorderSide(color: ws.border)),
    ),
    child: ListView(
      scrollDirection: Axis.horizontal,
      children: [
        for (final tab in _tabs)
          InkWell(
            key: Key('view ${tab.id}'),
            onTap: () => _select(tab),
            child: Container(
              alignment: Alignment.center,
              padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space3),
              decoration: BoxDecoration(
                border: Border(
                  bottom: BorderSide(
                    width: 2,
                    color: identical(tab, _tab)
                        ? ws.accent
                        : Colors.transparent,
                  ),
                ),
              ),
              child: Text(
                tab.name,
                style: TextStyle(
                  color: identical(tab, _tab) ? ws.text : ws.textMuted,
                  fontWeight: identical(tab, _tab) ? WsMetrics.fwMedium : null,
                ),
              ),
            ),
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
        if (_kind == BridgeSourceList.pullRequests)
          QueryAnchor(
            anchor: (toggle, open) => SecondaryButton(
              label: 'Filter',
              icon: LucideIcons.listFilter,
              onPressed: toggle,
            ),
            menu: (close) => ChoiceMenu(
              onClose: close,
              sections: [
                for (final field in const ['draft', 'review', 'checks'])
                  (
                    label: switch (field) {
                      'draft' => 'Draft',
                      'review' => 'Review',
                      _ => 'Checks',
                    },
                    choices: [
                      for (final (name, value, label) in _chipOptions)
                        if (name == field)
                          (
                            icon: LucideIcons.circleDot,
                            label: label,
                            checked: _chips[field] == value,
                            onTap: () => _setChip(
                              field,
                              _chips[field] == value ? null : value,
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
                    onTap: () => setState(() => _sort = null),
                  ),
                  for (final column in _columns)
                    if (column.sortable)
                      (
                        icon: LucideIcons.arrowUp,
                        label: column.id == 'number'
                            ? 'Number'
                            : '${column.label} A–Z',
                        checked: _sort == column.id,
                        onTap: () => setState(() => _sort = column.id),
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
                        checked: column.shown,
                        onTap: () => setState(() {
                          if (!_toggled.remove(column.id)) {
                            _toggled.add(column.id);
                          }
                        }),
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
          onPressed: list == null || list.rateLimited ? null : _refresh,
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
        for (final (field, value, label) in _chipOptions)
          if (_chips[field] == value)
            QueryChip(label: label, onTap: () => _setChip(field, null)),
      ],
    ),
  );

  Widget? _problemNotice(WsPalette ws, RepositoryList list) {
    final host = _reads.hostName(null);
    Widget box(List<Widget> children) => Container(
      key: const Key('repository notice'),
      width: double.infinity,
      padding: const EdgeInsets.all(WsMetrics.space3),
      decoration: BoxDecoration(
        color: ws.warningSubtle,
        borderRadius: BorderRadius.circular(WsMetrics.radius),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        mainAxisSize: MainAxisSize.min,
        spacing: WsMetrics.space2,
        children: children,
      ),
    );
    final body = TextStyle(color: ws.warning, fontSize: WsMetrics.fsCompact);
    final checkAgain = SecondaryButton(
      label: 'Check again',
      onPressed: _refresh,
    );
    return switch (list.problem) {
      null => null,
      RepositoryProblem.signedOut => box([
        Text(
          'GitHub is not signed in on $host. Sign in from a terminal there:',
          style: body,
        ),
        Text('gh auth login', style: body.copyWith(fontFamily: 'monospace')),
        checkAgain,
      ]),
      RepositoryProblem.unknownAuth => box([
        Text(
          'Can’t tell if signed in on $host. GitHub answered in a form Watershed does not know.',
          style: body,
        ),
        checkAgain,
      ]),
      RepositoryProblem.cliMissing => box([
        Text('The GitHub CLI is not installed on $host.', style: body),
        checkAgain,
      ]),
      RepositoryProblem.rateLimited => box([
        Text(
          'GitHub’s rate limit is reached on $host. Refresh is available again in a minute.',
          style: body,
        ),
      ]),
      RepositoryProblem.notFound => box([
        Text(
          'Not found or no access',
          style: body.copyWith(fontWeight: WsMetrics.fwSemibold),
        ),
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
      RepositoryProblem.unreachable => box([
        Text('Can’t reach $host.', style: body),
        SecondaryButton(label: 'Retry', onPressed: _refresh),
      ]),
      RepositoryProblem.noCheckout => box([
        Text(
          'No checkout here',
          style: body.copyWith(fontWeight: WsMetrics.fwSemibold),
        ),
        Text(
          'No project on $host has this repository as a remote.',
          style: body,
        ),
      ]),
      RepositoryProblem.other => box([
        Text(
          list.problemText ?? 'GitHub could not list the $_nouns.',
          style: body,
        ),
        SecondaryButton(label: 'Retry', onPressed: _refresh),
      ]),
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
    return Stack(
      children: [
        Column(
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
                        return MouseRegion(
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
                                      repositoryCell(
                                        context,
                                        row,
                                        column.id,
                                        threads: _threads,
                                        now: now,
                                      ),
                                    ),
                                  _menuSlot(context, row, repository),
                                ],
                              ),
                            ),
                          ),
                        );
                      },
                    ),
            ),
          ],
        ),
        if (list.waitingCount > 0)
          Positioned(
            top: 34,
            left: 0,
            right: 0,
            child: Center(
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
                    plural(list.waitingCount, 'new $_noun'),
                    style: TextStyle(
                      color: ws.onAccent,
                      fontSize: WsMetrics.fsCompact,
                    ),
                  ),
                ),
              ),
            ),
          ),
      ],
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
