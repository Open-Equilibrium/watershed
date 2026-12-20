import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter/semantics.dart';

import '../controls.dart';
import '../format.dart';
import '../rust/api/git.dart';
import '../rust/api/session.dart';
import '../rust/api/source.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'repository_add_model.dart';
import 'repository_columns.dart';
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
const _unwired = 'Not available here yet';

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

  BridgeSource? _source;
  String? _environment;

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
    unawaited(_load());
  }

  @override
  void dispose() {
    _list?.watch(false);
    _list?.removeListener(_changed);
    _searchDelay?.cancel();
    _grid.dispose();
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
    });
    await _followRename();
    await _reloadTabs(null);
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
        repositoryTo: BridgeSourceRepository(owner: to.owner, name: to.name),
      );
    } on Object catch (error) {
      widget.state.report('Liquid did not follow GitHub’s rename: $error');
      return;
    }
    widget.state.inform('Followed GitHub’s rename of the repository.');
    await _reloadSource();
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
    _select(tabs.where((tab) => tab.id == select).firstOrNull ?? tabs.first);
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
    list.bind(
      reads: _reads,
      repository: repository,
      environment: _environment,
      onNotFound: () => widget.state.repositoryLists.forget(source.id),
    );
    list.addListener(_changed);
    list.watch(true);
    setState(() {
      _tab = tab;
      _list = list;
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
    await list.refresh(_query());
    if (!mounted || list.problem != null) return;
    unawaited(
      SemanticsService.sendAnnouncement(
        View.of(context),
        'Read ${plural(_visible(list).length, _noun)}',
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

  String get _nouns => '${_noun}s';

  String get _listTitle => switch (_kind) {
    BridgeSourceList.pullRequests => 'Pull requests',
    BridgeSourceList.issues => 'Issues',
    BridgeSourceList.branches => 'Branches',
  };

  bool get _filtered => _search.isNotEmpty || _chips.isNotEmpty;

  List<RepositoryColumn> get _columns => columnsOf(_kind);

  List<RepositoryRow> _visible(RepositoryList list) {
    final sort = _sort;
    if (sort == null) return list.rows;
    return [...list.rows]..sort((a, b) => compareRows(sort, a, b));
  }

  void _moveFocus(int by, RepositoryList list) {
    final rows = _visible(list);
    if (rows.isEmpty) return;
    final at = (rows.indexWhere((row) => row.key == _focusKey) + by).clamp(
      0,
      rows.length - 1,
    );
    setState(() => _focusKey = rows[at].key);
    if (!_scroll.hasClients) return;
    final top = at * _rowHeight;
    final position = _scroll.position;
    if (top < position.pixels) {
      _scroll.jumpTo(top);
    } else if (top + _rowHeight >
        position.pixels + position.viewportDimension) {
      _scroll.jumpTo(top + _rowHeight - position.viewportDimension);
    }
  }

  void _focus(String key) {
    setState(() => _focusKey = key);
    _grid.requestFocus();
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
    return CallbackShortcuts(
      bindings: {
        const SingleActivator(LogicalKeyboardKey.keyR, meta: true): _askRefresh,
        const SingleActivator(LogicalKeyboardKey.arrowDown): () {
          if (_grid.hasPrimaryFocus && list != null) _moveFocus(1, list);
        },
        const SingleActivator(LogicalKeyboardKey.arrowUp): () {
          if (_grid.hasPrimaryFocus && list != null) _moveFocus(-1, list);
        },
        const SingleActivator(LogicalKeyboardKey.enter): () {
          if (!_grid.hasPrimaryFocus || list == null) return;
          for (final row in _visible(list)) {
            if (row.key == _focusKey) widget.onOpenRow?.call(row);
          }
        },
      },
      child: Focus(
        focusNode: _grid,
        child: ColoredBox(
          color: ws.card,
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              _header(ws, source.name),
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
                    : _body(context, ws, list),
              ),
              if (list != null && list.hasMore)
                Padding(
                  padding: const EdgeInsets.all(WsMetrics.space4),
                  child: Align(
                    alignment: Alignment.centerLeft,
                    child: SecondaryButton(
                      label: 'Load more $_nouns',
                      onPressed: list.loading ? null : () => list.loadMore(),
                    ),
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

  Widget _tabStrip(WsPalette ws) => Container(
    height: 34,
    padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space4),
    decoration: BoxDecoration(
      border: Border(bottom: BorderSide(color: ws.border)),
    ),
    child: ListView(
      scrollDirection: Axis.horizontal,
      children: [
        for (final (index, tab) in _tabs.indexed)
          Semantics(
            label:
                '${tab.name}, View tab ${index + 1} of ${_tabs.length}${identical(tab, _tab) ? ', selected' : ''}',
            button: true,
            selected: identical(tab, _tab),
            excludeSemantics: true,
            onTap: () => _select(tab),
            child: InkWell(
              key: Key('view ${tab.id}'),
              onTap: () => _select(tab),
              child: Container(
                alignment: Alignment.center,
                padding: const EdgeInsets.symmetric(
                  horizontal: WsMetrics.space3,
                ),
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
                    fontWeight: identical(tab, _tab)
                        ? WsMetrics.fwMedium
                        : null,
                  ),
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
    Widget box(List<Widget> children) => Semantics(
      key: const Key('repository notice'),
      liveRegion: true,
      container: true,
      child: Container(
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
      ),
    );
    final body = TextStyle(color: ws.warning, fontSize: WsMetrics.fsCompact);
    final checkAgain = SecondaryButton(
      label: 'Check again',
      onPressed: _askRefresh,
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
        Text('Install the GitHub CLI (gh) on $host', style: body),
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
        SecondaryButton(label: 'Retry', onPressed: _askRefresh),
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
        SecondaryButton(label: 'Retry', onPressed: _askRefresh),
      ]),
    };
  }

  Widget _body(BuildContext context, WsPalette ws, RepositoryList list) {
    final rows = _visible(list);
    final columns = [
      for (final column in _columns)
        if (!_hidden.contains(column.id)) column,
    ];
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
                              child: InkWell(
                                key: Key('row ${row.key}'),
                                onTap: () => _focus(row.key),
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
                                                now: now,
                                              ),
                                            ),
                                          ),
                                        ),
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
                    label: plural(list.waitingCount, 'new $_noun'),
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
