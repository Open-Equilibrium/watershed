import '../rust/third_party/meta_harness_core.dart';

import 'dart:async';

import 'package:flutter/foundation.dart' show setEquals;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter/semantics.dart';

import '../agent/page_notice.dart';
import '../agent/pull_request_order.dart';
import '../agent/session_menus.dart';
import '../dialog_form.dart' show nameAsked;
import '../controls.dart';
import '../diff/diff_settings.dart';
import '../format.dart';
import '../menu.dart';
import '../hidden_characters.dart';
import '../rust/api/git.dart';
import '../rust/api/session.dart';
import '../rust/api/source.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'device_views.dart';
import 'list_place.dart';
import 'lookup.dart';
import 'paste.dart' show writeClipboard;
import 'repository_columns.dart';
import 'repository_menus.dart';
import 'repository_notice.dart';
import 'repository_peek.dart';
import 'repository_rows.dart';
import 'repository_sections.dart';
import 'repository_source_actions.dart';
import 'repository_tabs.dart';
import 'repository_toolbar.dart';
import 'source_kind.dart' show sourceListName;
import 'table_view_parts.dart' show touchFirst;
import 'workspace_state.dart' show OpenPage;

class const SwitchPartIntent() extends Intent;

class const RepositoryListPage({
  super.key,
  required final ListPlace Function() place,
  final OpenPage? open,
  final VoidCallback? onClose,
  final DiffSettingsController? diffSettings,
}) extends StatefulWidget {
  @override
  State<RepositoryListPage> createState() => _RepositoryListPageState();
}

const _rowHeight = 34.0;
const _tallRowHeight = 52.0;
const _mouseMenu = 32.0;
const _titleRoom = 240.0 + WsMetrics.iconSm + WsMetrics.space2;
const _pullRequestLimit = 500;
const _candidateScopes = 10;
const _overWidth = 820.0;
const _tallWidth = 480.0;
const _roomyWidth = 640.0;
const _narrowColumns = {'title', 'number'};
const _besideColumns = {..._narrowColumns, 'status'};
const _aside = {'labels', 'hidden', 'host', 'group', 'query'};

const _fixed = {'state', 'involvement', 'group'};

const _many = {'labels', 'hidden'};

typedef _Entry = ({
  ListSection section,
  RepositoryRow? row,
  bool foot,
  double height,
});

class _RepositoryListPageState() extends State<RepositoryListPage> {
  late final _place = widget.place();
  final _grid = FocusNode(debugLabel: 'repository grid');
  final _scroll = ScrollController();
  List<BridgeSourceTab> _tabs = const [];
  BridgeSourceTab? _tab;
  RepositoryList? _list;
  List<BridgeHostThread> _threads = const [];
  Timer? _searchDelay;
  final _search = TextEditingController();
  final _searchFocus = FocusNode(debugLabel: 'repository search');
  final _changes = ValueNotifier<int>(0);
  BridgeIssueCandidates? _candidates;
  var _loaded = false;
  RowTarget? _focused;
  var _loads = 0;
  var _sizesRead = 0;
  var _threadsRead = false;
  var _covered = false;
  var _shownIds = const <String>{};
  (Object, List<ListSection>)? _sectioned;
  RepositoryRow? _peek;
  OpenCheckout? _peekCheckout;
  var _expanded = false;
  final _peekFocus = FocusNode(debugLabel: 'repository peek');
  final _menu = GlobalKey<MenuButtonState<VoidCallback>>();
  final _hover = ValueNotifier<RowTarget?>(null);
  final _sizes = PullRequestSizes();

  ListScope? _scope;
  List<CheckoutHost>? _checkoutHosts;
  late final AppLifecycleListener _front;

  BridgeSourceList get _kind => _place.kind;

  String? get _sort => _tab?.setup.sort;

  Set<String> get _hidden => {...?_tab?.setup.hidden};

  List<BridgeSourceFilter> get _held =>
      _tab?.setup.filters ?? const <BridgeSourceFilter>[];

  String? _value(String field) => _values(field).firstOrNull;

  String? get _group => _place.onDevice && _kind == .pullRequests
      ? _value('group') ?? 'involvement'
      : null;

  List<String> _values(String field) => [
    for (final filter in _held)
      if (filter.field == field) filter.value,
  ];

  List<FilterSection> get _filters => filtersOf(
    _kind,
    _list?.rows ?? const [],
    listing: _list?.issues,
    candidates: _candidates,
    held: {for (final filter in _held) filter.field},
    projects: _place.onDevice,
  );

  @override
  void initState() {
    super.initState();
    _place.addListener(_reread);
    _search.text = _place.searchOf(_place.chosen);
    _sizes.addListener(() => setState(() => _sizesRead++));
    _front = AppLifecycleListener(
      onHide: () => _list?.watch(false),
      onShow: _shown,
    );
    unawaited(_load());
  }

  @override
  void dispose() {
    _place.dispose();
    _front.dispose();
    _list?.watch(false);
    _list?.removeListener(_changed);
    _searchDelay?.cancel();
    _grid.dispose();
    _peekFocus.dispose();
    _hover.dispose();
    _sizes.dispose();
    _scroll.dispose();
    _search.dispose();
    _searchFocus.dispose();
    _changes.dispose();
    super.dispose();
  }

  Future<void> _load() async {
    final load = ++_loads;
    final scope = await _place.scope();
    if (!mounted || load != _loads) return;
    final first = _tab == null;
    if (_peek case final peek? when scope?.unopenable(peek) != null) {
      _setPeek(null);
    }
    setState(() {
      if (scope != _scope) {
        _threads = const [];
        _candidates = null;
      }
      _loaded = true;
      _scope = scope;
      _checkoutHosts = null;
      _threadsRead = false;
    });
    if (scope == null) return;
    await _reloadTabs();
    if (widget.open?.peek case final row? when mounted && first) {
      _showFound(row);
    }
  }

  Future<void> _readThreads(ListScope scope) async {
    _threadsRead = true;
    final List<BridgeHostThread> threads;
    try {
      threads = await scope.threads();
    } on Object {
      return;
    }
    if (mounted && scope == _scope) setState(() => _threads = threads);
  }

  @override
  void didUpdateWidget(RepositoryListPage old) {
    super.didUpdateWidget(old);
    final want = widget.open?.tab;
    if (want != null && !identical(widget.open, old.open) && want != _tab?.id) {
      if (_tabs.byId(want) case final tab?) {
        _select(tab);
      }
    }
    final row = widget.open?.peek;
    if (row != null && !identical(row, old.open?.peek) && _tab != null) {
      _showFound(row);
    }
  }

  void _showFound(RepositoryRow row) {
    setState(() => _focused = row.target);
    _setPeek(row);
  }

  Future<void> _reloadTabs([String? select]) async {
    final tabs = await _place.views();
    if (!mounted) return;
    setState(() => _tabs = tabs);
    final want = select ?? _tab?.id ?? widget.open?.tab ?? _place.chosen;
    if (tabs.byId(want) ?? tabs.firstOrNull case final chosen?) _select(chosen);
  }

  void _replace(BridgeSourceTab edited) {
    setState(() {
      if (_tab?.id == edited.id) _tab = edited;
      _tabs = [for (final tab in _tabs) tab.id == edited.id ? edited : tab];
    });
    _changes.value++;
    _readShown();
    if (_query() != _list?.asked) _refresh();
  }

  void _edit(BridgeSourceTabSetup Function(BridgeSourceTabSetup setup) change) {
    final tab = _tab;
    if (tab == null) return;
    final edited = tabWith(tab, setup: change(tab.setup));
    _replace(edited);
    unawaited(_tabWrite('save', () => _place.save(edited)));
  }

  void _select(BridgeSourceTab tab) {
    final scope = _scope;
    if (scope == null) return;
    _list?.watch(false);
    _list?.removeListener(_changed);
    final list = _place.lists.of(_place.listKey(tab))
      ..bind(scope, onNotFound: _place.lost)
      ..addListener(_changed);
    list.watch(!_covered);
    if (tab.id != _tab?.id) _setPeek(null);
    setState(() {
      _tab = tab;
      _list = list;
    });
    _refresh();
  }

  void _shown() {
    final list = _list;
    if (list == null || _covered) return;
    list.watch(true);
    final read = list.refreshedAt;
    if (read == null || DateTime.now().difference(read) >= list.interval) {
      _refresh();
    }
  }

  void _cover(bool covered) {
    if (covered == _covered) return;
    _covered = covered;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      _covered ? _list?.watch(false) : _shown();
    });
  }

  void _changed() {
    if (!mounted) return;
    setState(() {});
    _readShown();
    final problem = _list?.problem;
    final scope = _scope;
    if (_checkoutHosts == null &&
        scope != null &&
        (problem == .unreachable || problem == .noCheckout)) {
      _checkoutHosts = const [];
      unawaited(
        _place.hosts(scope).then((hosts) {
          if (mounted && identical(scope, _scope)) {
            setState(() => _checkoutHosts = hosts);
          }
        }),
      );
    }
  }

  Future<void> _reread() async {
    _list?.forgetThreads();
    await _load();
  }

  Future<void> _addView(BridgeSourceTab view) async {
    final from = _tab?.id;
    await _tabWrite('add', () async {
      final id = await _place.add(
        view.name,
        view.setup,
        after: _tabs.lastOrNull?.id,
      );
      if (mounted && _tab?.id == from) await _reloadTabs(id);
    });
  }

  void _pick(BridgeSourceTab view) {
    _searchDelay?.cancel();
    _searchFocus.unfocus();
    if (!_place.onDevice) return _select(view);
    _place.choose(view);
    _search.text = _place.searchOf(view.id);
    unawaited(_reloadTabs(view.id));
  }

  Future<void> _saveCurrent() async {
    final setup = _tab?.setup;
    if (setup == null) return;
    final name = await nameAsked(
      context,
      title: 'Save current view',
      action: 'Save',
      label: 'View name',
      hint: _place.onDevice
          ? 'Keeps the search, filters, sort, group and columns on this device.'
          : 'Keeps the filters, sort and columns in the Workspace.',
      problem: (typed) => typed.isEmpty ? null : viewNameProblem(typed, _tabs),
    );
    if (name == null) return;
    await _addView(
      BridgeSourceTab(id: name, list: _kind, name: name, setup: setup),
    );
  }

  RepositoryQuery _query() => RepositoryQuery(
    list: _kind,
    filters: {
      for (final filter in _held)
        if (!_aside.contains(filter.field)) filter.field: filter.value,
    },
    search: _search.text.trim(),
    labels: _values('labels'),
    hidden: _values('hidden'),
    tracker: _value('host'),
    sort: _kind == .issues && _sort == 'created' ? _sort : null,
  );

  Future<void> _readCandidates() async {
    final list = _list;
    final from = _scope;
    final scopes = list?.issues?.scopes ?? const <IssueScope>[];
    final git = list?.checkout?.git;
    if (scopes.isEmpty || git == null) return;
    Object? failed;
    final answers = await Future.wait([
      for (final scope in scopes.take(_candidateScopes))
        git
            .issueCandidates(scope)
            .then<BridgeIssueCandidates?>(
              (read) => read,
              onError: (Object error) {
                failed = error;
                return null;
              },
            ),
    ]);
    if (!mounted || from != _scope || !identical(list, _list)) return;
    final read = answers.nonNulls.toList();
    if (read.isEmpty) {
      return _place.report('The labels could not be read. $failed');
    }
    List<BridgeIssueChoice> merged(
      List<BridgeIssueChoice> Function(BridgeIssueCandidates) of,
    ) => {
      for (final answer in read)
        for (final choice in of(answer)) choice.value: choice,
    }.values.toList();
    setState(
      () => _candidates = BridgeIssueCandidates(
        labels: merged((read) => read.labels),
        assignees: merged((read) => read.assignees),
        truncated: read.any((read) => read.truncated),
      ),
    );
    _changes.value++;
  }

  void _refresh() {
    if (_list == null) return;
    unawaited(_list!.refresh(_query()));
  }

  void _askRefresh() {
    if (_place.onDevice) return unawaited(_reread());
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

  void _setFilter(String field, String? value) => _edit(
    (setup) => setupWith(setup, filters: _toggled(setup.filters, field, value)),
  );

  static List<BridgeSourceFilter> _toggled(
    List<BridgeSourceFilter> held,
    String field,
    String? value,
  ) {
    final many = _many.contains(field);
    final on = held.any((one) => one.field == field && one.value == value);
    final off = on && !_fixed.contains(field);
    return [
      for (final filter in held)
        if (filter.field != field ||
            (many && value != null && filter.value != value))
          filter,
      if (value != null && !off) BridgeSourceFilter(field: field, value: value),
    ];
  }

  void _clearFilters() {
    _searchDelay?.cancel();
    _search.clear();
    final chips = {for (final chip in chipsOf(_filters, _held)) chip.field};
    _edit(
      (setup) => setupWith(
        setup,
        filters: [
          for (final filter in setup.filters)
            if (!chips.contains(filter.field) && filter.field != 'query')
              filter,
        ],
      ),
    );
  }

  void _toggleColumn(String id) {
    final hidden = [..._hidden];
    if (!hidden.remove(id)) hidden.add(id);
    _edit((setup) => setupWith(setup, hidden: hidden));
  }

  String get _noun =>
      _nouns.replaceFirst(RegExp(_kind == .branches ? r'es$' : r's$'), '');

  String get _nouns => _listTitle.toLowerCase();

  String get _listTitle => sourceListName(_kind);

  bool get _filtered =>
      _search.text.isNotEmpty || chipsOf(_filters, _held).isNotEmpty;

  bool get _narrowed =>
      (_value('state') ?? 'open') != 'open' ||
      (_value('involvement') ?? 'all') != 'all';

  List<RepositoryColumn> get _columns => columnsOf(
    _kind,
    several: _scope?.several ?? false,
    mixed: _scope?.mixed ?? false,
  );

  List<RepositoryColumn> _shownColumns(double width) {
    bool kept(RepositoryColumn column) =>
        _besideColumns.contains(column.id) ||
        column.id == (_pullRequestSort == null ? _sort ?? 'updated' : '');
    final shown = [
      for (final column in _columns)
        if (!_hidden.contains(column.id) && (_peek == null || kept(column)))
          column,
    ];
    var room = width - 2 * WsMetrics.space4 - _menuWidth(false) - _titleRoom;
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

  List<ListSection> _sections(RepositoryList list) {
    final by = _pullRequestSort;
    final searched =
        _place.onDevice &&
        _search.text.isNotEmpty &&
        (by == .ready || by == .blocked);
    final parts = list.parts;
    final of = (
      list.rows,
      list.issues,
      parts.join('\n'),
      searched,
      _sort,
      _group,
      _sizesRead,
    );
    if (_sectioned case (final made, final sections) when made == of) {
      return sections;
    }
    final sections = [
      for (final part in parts)
        for (final section in sectionsOf(
          parts.length == 1
              ? list.rows
              : [
                  for (final row in list.rows)
                    if (list.partOf(row) == part) row,
                ],
          kind: _kind,
          sort: searched ? relevance : _sort,
          group: _group,
          size: _sizes.of,
        ))
          parts.length == 1
              ? section
              : (
                  heading: _partName(list, part),
                  count: null,
                  part: part,
                  rows: section.rows,
                ),
    ];
    _sectioned = (of, sections);
    return sections;
  }

  String _partName(RepositoryList list, String host) {
    final tracker = list.issues?.trackers
        .where((tracker) => tracker.host == host)
        .firstOrNull;
    return [
      if (tracker != null) trackerNameOf(tracker.tracker),
      escapeHidden(host),
      if (tracker != null) plural(tracker.projects, 'project'),
    ].join(' · ');
  }

  List<_Entry> _entries(RepositoryList list, double rowHeight) => [
    for (final section in _sections(list)) ...[
      if (section.heading != null)
        (section: section, row: null, foot: false, height: _rowHeight),
      for (final row in section.rows)
        (section: section, row: row, foot: false, height: rowHeight),
      if (section.part case final part? when list.hasMoreOf(part))
        (section: section, row: null, foot: true, height: 48),
    ],
  ];

  List<RepositoryRow> _visible(RepositoryList list) => [
    for (final section in _sections(list)) ...section.rows,
  ];

  PullRequestSort? get _pullRequestSort =>
      _kind == .pullRequests ? PullRequestSort.named(_sort) : null;

  void _readShown() {
    final list = _list;
    final scope = _scope;
    final checkout = list?.checkout;
    if (scope != null && !_threadsRead && _shownIds.contains('thread')) {
      unawaited(_readThreads(scope));
    }
    if (list == null || checkout == null || _kind != .pullRequests) return;
    if (_pullRequestSort?.measures != true && !_shownIds.contains('changes')) {
      return;
    }
    unawaited(
      _sizes.read(checkout.git, [
        for (final row in list.rows)
          if (row is PullRequestRow) row.summary,
      ], project: _scope?.several ?? true ? null : checkout.root),
    );
  }

  var _shownRowHeight = _rowHeight;

  RepositoryRow? _moveFocus(int by, RepositoryList list) {
    final rows = _visible(list);
    if (rows.isEmpty) return null;
    final at = (rows.indexWhere((row) => row.target == _focused) + by).clamp(
      0,
      rows.length - 1,
    );
    setState(() => _focused = rows[at].target);
    if (_scroll.hasClients) {
      var top = 0.0;
      var height = _shownRowHeight;
      for (final entry in _entries(list, _shownRowHeight)) {
        height = entry.height;
        if (entry.row?.target == _focused) break;
        top += height;
      }
      final position = _scroll.position;
      if (top < position.pixels) {
        _scroll.jumpTo(top);
      } else if (top + height > position.pixels + position.viewportDimension) {
        _scroll.jumpTo(top + height - position.viewportDimension);
      }
    }
    return rows[at];
  }

  void _focus(RowTarget row) {
    setState(() => _focused = row);
    _grid.requestFocus();
  }

  void _move(int by, RepositoryList list) {
    final row = _moveFocus(by, list);
    if (row != null && _peek != null) _setPeek(row);
  }

  void _focusedRow(RepositoryList list, void Function(RepositoryRow) act) {
    for (final row in _visible(list)) {
      if (row.target == _focused) act(row);
    }
  }

  void _tap(RepositoryRow row) {
    _focus(row.target);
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
    _showMenu(row);
  }

  void _openOnGitHub(RepositoryRow row) {
    if (row.url.isNotEmpty) unawaited(openInBrowser(_place.session, row.url));
  }

  void _setPeek(RepositoryRow? row) {
    final scope = _scope;
    final shown = row == null || scope == null ? null : peekRowOf(row);
    if (shown != null && scope?.unopenable(shown) != null) {
      return _place.report(scope!.unopenable(shown)!);
    }
    final checkout = shown == null
        ? null
        : scope?.opening(shown, _list?.checkout);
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
    if (!_grid.hasPrimaryFocus || list == null) return .ignored;
    final keys = <SingleActivator, VoidCallback>{
      const SingleActivator(.arrowDown): () => _move(1, list),
      const SingleActivator(.arrowUp): () => _move(-1, list),
      const SingleActivator(.enter): () => _focusedRow(list, _open),
      const SingleActivator(.enter, meta: true): () =>
          _focusedRow(list, _openOnGitHub),
      if (_peek != null) const SingleActivator(.escape): _closePeek,
      const SingleActivator(.f10, shift: true): _openMenu,
      const SingleActivator(.contextMenu): _openMenu,
    };
    for (final MapEntry(key: activator, value: run) in keys.entries) {
      if (activator.accepts(event, .instance)) {
        run();
        return .handled;
      }
    }
    return .ignored;
  }

  MenuButton<VoidCallback> _rowMenu(
    BuildContext context,
    RepositoryRow row,
    ListScope scope,
    double size,
  ) => MenuButton<VoidCallback>(
    key: row.target == _focused ? _menu : null,
    trigger: (open) => LiquidIconButton(
      icon: LucideIcons.ellipsis,
      tooltip: 'More',
      semanticsLabel: 'More actions for ${row.title}',
      size: size,
      onPressed: open,
    ),
    end: true,
    width: 240,
    onSelected: (run) => run(),
    entries: (choose) => RepositoryActions(
      state: _place.session,
      scope: scope,
      known: _list?.checkout,
    ).entries(context, row, choose),
  );

  double _menuWidth(bool tall) => tall || touchFirst ? touchTarget : _mouseMenu;

  Widget _menuSlot(
    BuildContext context,
    RepositoryRow row,
    ListScope scope, {
    required bool tall,
  }) => SizedBox(
    width: _menuWidth(tall),
    child: ValueListenableBuilder<RowTarget?>(
      valueListenable: _hover,
      builder: (context, hovered, _) =>
          !tall &&
              !touchFirst &&
              hovered != row.target &&
              row.target != _focused
          ? const SizedBox.shrink()
          : KeyedSubtree(
              key: Key('row menu ${row.key}'),
              child: _rowMenu(context, row, scope, _menuWidth(tall)),
            ),
    ),
  );

  void _showMenu(RepositoryRow row) {
    _focus(row.target);
    WidgetsBinding.instance.addPostFrameCallback(
      (_) => _menu.currentState?.show(),
    );
  }

  Widget _missing(WsPalette ws) => ColoredBox(
    color: ws.card,
    child: Column(
      crossAxisAlignment: .stretch,
      children: [
        _header(ws),
        Expanded(
          child: _loaded
              ? _place.missing(_askRefresh) ?? const SizedBox.shrink()
              : const PageNotice('Loading…'),
        ),
      ],
    ),
  );

  Widget? _notice(WsPalette ws, ListScope scope, RepositoryList list) =>
      repositoryNoticeOf(
        ws,
        list,
        scope: scope,
        nouns: _nouns,
        other: _checkoutHosts
            ?.where((other) => other.environment != scope.environment)
            .firstOrNull,
        onRetry: _askRefresh,
        onReadThrough: (other) => unawaited(_place.readThrough(other)),
        gone: _place.goneActions(_askRefresh),
        onSettings: _place.onSettings,
      );

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final scope = _scope;
    if (scope == null) {
      return widget.onClose == null ? const SizedBox.shrink() : _missing(ws);
    }
    return Actions(
      actions: {
        if (_peek != null)
          SwitchPartIntent: CallbackAction<SwitchPartIntent>(
            onInvoke: (_) => _toggleFocus(),
          ),
      },
      child: CallbackShortcuts(
        bindings: {
          const SingleActivator(.keyR, meta: true): _askRefresh,
          const SingleActivator(.keyF, meta: true): _searchFocus.requestFocus,
          const SingleActivator(.f6): _toggleFocus,
        },
        child: Focus(
          focusNode: _grid,
          autofocus: widget.onClose != null,
          onKeyEvent: (_, event) => _gridKey(event),
          child: ColoredBox(
            color: ws.card,
            child: Column(
              crossAxisAlignment: .stretch,
              children: [
                _header(ws),
                Expanded(
                  child: LayoutBuilder(
                    builder: (context, box) =>
                        _split(context, ws, scope, box.maxWidth),
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }

  Widget _split(
    BuildContext context,
    WsPalette ws,
    ListScope scope,
    double width,
  ) {
    final peek = _peek;
    final checkout = _peekCheckout;
    final opened = peek != null && checkout != null;
    final over = width < _overWidth;
    final covered = opened && (over || _expanded);
    _cover(covered);
    return Row(
      crossAxisAlignment: .stretch,
      children: [
        if (!covered)
          Expanded(
            child: LayoutBuilder(
              builder: (context, box) =>
                  _listSide(context, ws, scope, box.maxWidth),
            ),
          ),
        if (opened)
          SizedBox(
            key: ValueKey(peek.target),
            width: covered ? width : (width * 0.44).clamp(360, 540),
            child: RepositoryPeek(
              focusNode: _peekFocus,
              state: _place.session,
              row: peek,
              checkout: checkout,
              expanded: _expanded,
              over: over,
              diffSettings: widget.diffSettings,
              onChanged: _refresh,
              onExpand: over
                  ? null
                  : () => setState(() => _expanded = !_expanded),
              onClose: _closePeek,
            ),
          ),
      ],
    );
  }

  Widget _listSide(
    BuildContext context,
    WsPalette ws,
    ListScope scope,
    double width,
  ) {
    final list = _list;
    final notice = list == null ? null : _notice(ws, scope, list);
    final tab = _tab;
    final tall = width < _tallWidth;
    final columns = tall ? null : _shownColumns(width);
    _shownRowHeight = tall
        ? _tallRowHeight
        : touchFirst
        ? touchTarget
        : _rowHeight;
    final ids = {
      for (final column in columns ?? const <RepositoryColumn>[]) column.id,
    };
    if (!setEquals(ids, _shownIds)) {
      _shownIds = ids;
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) _readShown();
      });
    }
    return Column(
      key: const Key('repository list'),
      crossAxisAlignment: .stretch,
      children: [
        _titleBlock(context, ws, scope, tall: tall),
        if (tab != null)
          RepositoryTabStrip(
            tabs: _tabs,
            selected: tab,
            copies: _place.copies,
            drifted: _place.drifted,
            onSelect: _pick,
            onKeep: (view) =>
                unawaited(_tabWrite('save', () => _place.keep(view))),
            onSaveCurrent: () => unawaited(_saveCurrent()),
            onRename: _renameTab,
            onCopyLink: _place.linkOf(tab) == null ? null : _copyLink,
            onDelete: _deleteTab,
            onMove: _moveTab,
            onAddView: (view) {
              if (_place.onDevice) _search.clear();
              unawaited(_addView(view));
            },
          ),
        RepositoryToolbar(
          kind: _kind,
          nouns: _nouns,
          list: list,
          filters: _filters,
          held: _held,
          columns: _columns,
          sort: _sort,
          hidden: _hidden,
          groups: [
            if (_group != null) ...[
              'none',
              'involvement',
              if (scope.several) 'project',
            ],
          ],
          group: _group,
          compact: width < _roomyWidth,
          search: _search,
          searchFocus: _searchFocus,
          changes: _changes,
          onSearch: _searchFor,
          onFilter: _setFilter,
          onClear: _clearFilters,
          onFilters: _kind == .issues
              ? () => unawaited(_readCandidates())
              : null,
          onSort: (sort) =>
              _edit((setup) => setupWith(setup, sort: () => sort)),
          onGroup: (group) => _setFilter('group', group),
          onToggleColumn: _toggleColumn,
          onRefresh: _askRefresh,
        ),
        if (notice != null)
          BoundedStrip(
            height: 120,
            padding: const .fromLTRB(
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
              : _table(context, ws, scope, list, columns),
        ),
        if (list != null)
          if (list.parts case [final part]) ?_foot(ws, list, part, whole: true),
      ],
    );
  }

  Widget? _foot(
    WsPalette ws,
    RepositoryList list,
    String part, {
    required bool whole,
  }) {
    if (!list.hasMoreOf(part)) return null;
    final failed = list.moreFailed[part];
    final loading = list.loadingMore == part;
    final muted = compactStyle(ws.textMuted);
    final full =
        _kind == .pullRequests && list.rows.length >= _pullRequestLimit;
    final sorted = _pullRequestSort?.label;
    return Padding(
      padding: whole
          ? const .all(WsMetrics.space4)
          : const .symmetric(horizontal: WsMetrics.space4),
      child: Wrap(
        spacing: WsMetrics.space3,
        crossAxisAlignment: .center,
        children: [
          if (full)
            Text('Narrow your search to find more $_nouns.', style: muted)
          else ...[
            if (failed != null)
              Tooltip(
                message: failed,
                child: Text(
                  'The next page did not load.',
                  style: compactStyle(ws.danger),
                ),
              ),
            SecondaryButton(
              label: loading
                  ? 'Loading…'
                  : failed != null
                  ? 'Retry'
                  : 'Load more $_nouns',
              onPressed: list.loading ? null : () => list.loadMore(part),
              disabledReason: 'Loading…',
            ),
          ],
          if (whole && !full)
            Text(
              [
                '${list.rows.length} loaded.',
                if (sorted != null) '$sorted sorts the loaded $_nouns.',
              ].join(' '),
              style: muted,
            ),
        ],
      ),
    );
  }

  Widget _header(WsPalette ws) => Container(
    height: WsMetrics.rowHeader,
    padding: const .only(left: WsMetrics.space7, right: WsMetrics.space4),
    decoration: widget.onClose == null ? null : ruledBox(ws),
    child: LayoutBuilder(
      builder: (context, box) => Row(
        children: [
          Expanded(
            child: Row(
              children: [
                if (_place.name.isNotEmpty && box.maxWidth >= _tallWidth) ...[
                  Flexible(
                    child: OneLine(_place.name, TextStyle(color: ws.textMuted)),
                  ),
                  Padding(
                    padding: const .symmetric(horizontal: WsMetrics.space2),
                    child: Text('›', style: TextStyle(color: ws.textMuted)),
                  ),
                ],
                Text(
                  _listTitle,
                  style: TextStyle(
                    color: ws.text,
                    fontWeight: WsMetrics.fwMedium,
                  ),
                ),
              ],
            ),
          ),
          if (widget.onClose case final close?)
            LiquidIconButton(
              icon: LucideIcons.x,
              tooltip: 'Close $_nouns',
              onPressed: close,
            ),
        ],
      ),
    ),
  );

  Widget _titleBlock(
    BuildContext context,
    WsPalette ws,
    ListScope scope, {
    required bool tall,
  }) => Padding(
    padding: .fromLTRB(
      tall ? WsMetrics.space4 : WsMetrics.space7,
      WsMetrics.space2,
      WsMetrics.space4,
      WsMetrics.space2,
    ),
    child: Column(
      crossAxisAlignment: .start,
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
          '${scope.label} · read through ${scope.host}',
          style: compactStyle(ws.textMuted),
        ),
      ],
    ),
  );

  void _copyLink(BridgeSourceTab tab) =>
      unawaited(writeClipboard(_place.linkOf(tab)!));

  void _renameTab(BridgeSourceTab tab, String name) {
    if (viewNameProblem(name, _tabs, renaming: tab.id) case final problem?
        when _place.onDevice) {
      return _place.report(problem);
    }
    _replace(tabWith(tab, name: name));
    unawaited(_tabWrite('rename', () => _place.rename(tab, name)));
  }

  void _deleteTab(BridgeSourceTab tab) {
    final at = _tabs.indexOf(tab);
    final next = at > 0 ? _tabs[at - 1] : _tabs.elementAtOrNull(at + 1);
    final shown = tab.id == _tab?.id;
    if (shown && _place.onDevice) _search.text = _place.searchOf(next?.id);
    unawaited(
      _tabWrite(
        'delete',
        () => _place.remove(tab),
        select: shown ? next : null,
      ),
    );
  }

  void _moveTab(String moved, String? after) =>
      unawaited(_tabWrite('move', () => _place.move(moved, after)));

  Future<void> _tabWrite(
    String verb,
    Future<void> Function() write, {
    BridgeSourceTab? select,
  }) async {
    final left = _tab?.id;
    try {
      await write();
    } on Object catch (error) {
      _place.report('Liquid did not $verb this View tab: $error');
      select = null;
    }
    if (!mounted) return;
    if (select != null && left == _tab?.id) {
      _place.choose(select);
      return _reloadTabs(select.id);
    }
    final tabs = await _place.views();
    if (!mounted) return;
    setState(() {
      _tabs = tabs;
      _tab = tabs.byId(_place.chosen ?? _tab?.id) ?? _tab;
    });
  }

  void _searchFor(String text) {
    _searchDelay?.cancel();
    _searchDelay = Timer(const Duration(milliseconds: 300), () {
      if (!mounted) return;
      if (_place.onDevice) {
        final typed = _search.text.trim();
        return _edit(
          (setup) => setupWith(
            setup,
            filters: [
              for (final filter in setup.filters)
                if (filter.field != 'query') filter,
              if (typed.isNotEmpty)
                BridgeSourceFilter(field: 'query', value: typed),
            ],
          ),
        );
      }
      _refresh();
    });
  }

  Widget _heading(WsPalette ws, ListSection section) => Semantics(
    header: true,
    child: Container(
      alignment: .bottomLeft,
      padding: const .only(left: WsMetrics.space4, bottom: WsMetrics.space2),
      decoration: ruledBox(ws),
      child: Text.rich(
        TextSpan(
          text: section.heading,
          children: [
            if (section.count case final count?)
              TextSpan(
                text: '  $count',
                style: TextStyle(color: ws.textMuted, fontWeight: .normal),
              ),
          ],
        ),
        style: smallStyle(ws.text, WsMetrics.fwMedium),
      ),
    ),
  );

  Widget _table(
    BuildContext context,
    WsPalette ws,
    ListScope scope,
    RepositoryList list,
    List<RepositoryColumn>? columns,
  ) {
    final entries = _entries(list, _shownRowHeight);
    final now = DateTime.now();
    final empty = entries.isEmpty && list.problem == null;
    final count = list.rows.length;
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
              plural(count, 'row'),
              if (list.refreshedAt case final at?)
                'refreshed ${spokenAgo(at, now)}',
            ].join(', '),
            child: Column(
              children: [
                if (columns != null) _columnHeads(ws, columns),
                Expanded(
                  child: empty
                      ? _emptyBody(ws, list)
                      : ListView.builder(
                          controller: _scroll,
                          itemExtentBuilder: (index, _) =>
                              entries.elementAtOrNull(index)?.height,
                          itemCount: entries.length,
                          itemBuilder: (context, index) {
                            final (:section, :row, :foot, height: _) =
                                entries[index];
                            if (foot) {
                              return _foot(
                                ws,
                                list,
                                section.part!,
                                whole: false,
                              );
                            }
                            return row == null
                                ? _heading(ws, section)
                                : _row(
                                    context,
                                    ws,
                                    scope,
                                    list,
                                    row,
                                    columns,
                                    now,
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

  Widget _emptyBody(WsPalette ws, RepositoryList list) {
    final hidden = _values('hidden');
    final projects = list.issues?.projects ?? const <BridgeIssueProject>[];
    final (text, action) = list.loading
        ? ('Loading…', null)
        : projects.isNotEmpty &&
              projects.every((project) => hidden.contains(project.id))
        ? (
            'Every project is hidden',
            SecondaryButton(
              label: 'Show all projects',
              onPressed: () => _setFilter('hidden', null),
            ),
          )
        : _filtered
        ? (
            'No results',
            SecondaryButton(label: 'Clear filters', onPressed: _clearFilters),
          )
        : (_narrowed ? 'No results' : 'No $_nouns yet.', null);
    return Center(
      child: Column(
        mainAxisSize: .min,
        spacing: WsMetrics.space2,
        children: [
          Text(text, style: TextStyle(color: ws.textMuted)),
          ?action,
        ],
      ),
    );
  }

  Widget _columnHeads(WsPalette ws, List<RepositoryColumn> columns) =>
      Container(
        height: 30,
        padding: const .symmetric(horizontal: WsMetrics.space4),
        decoration: ruledBox(ws),
        child: Row(
          children: [
            for (final column in columns)
              _cell(
                column,
                Padding(
                  padding: .only(
                    left: column.id == 'title'
                        ? WsMetrics.iconSm + WsMetrics.space2
                        : 0,
                  ),
                  child: OneLine(column.label, compactStyle(ws.textFaint)),
                ),
              ),
            SizedBox(width: _menuWidth(false)),
          ],
        ),
      );

  Widget _row(
    BuildContext context,
    WsPalette ws,
    ListScope scope,
    RepositoryList list,
    RepositoryRow row,
    List<RepositoryColumn>? columns,
    DateTime now,
  ) {
    Widget value(String column) => repositoryCell(
      context,
      row,
      column,
      threads: _threads,
      several: scope.several,
      issueThreads: list.threadsOf,
      now: now,
      lines: row is PullRequestRow ? _sizes.linesOf(row.summary) : null,
      tagged: columns != null && _hidden.contains('labels'),
    );
    return Semantics(
      container: true,
      explicitChildNodes: true,
      label: spokenRow(row, now),
      child: MouseRegion(
        onEnter: (_) => _hover.value = row.target,
        onExit: (_) => _hover.value = null,
        child: InkWell(
          key: Key('row ${row.key}'),
          onTap: () => _tap(row),
          onSecondaryTap: () => _showMenu(row),
          onLongPress: () => _showMenu(row),
          child: Container(
            padding: const .symmetric(horizontal: WsMetrics.space4),
            color: row.target == _focused ? ws.selected : null,
            child: Row(
              children: [
                if (columns == null)
                  Expanded(
                    child: Column(
                      mainAxisAlignment: .center,
                      crossAxisAlignment: .start,
                      children: [
                        value('title'),
                        Padding(
                          padding: const .only(
                            left: WsMetrics.iconSm + WsMetrics.space2,
                          ),
                          child: Row(
                            spacing: WsMetrics.space2,
                            children: [
                              value('number'),
                              Flexible(child: value('status')),
                              value('updated'),
                            ],
                          ),
                        ),
                      ],
                    ),
                  )
                else
                  for (final column in columns)
                    _cell(
                      column,
                      MergeSemantics(
                        child: Semantics(
                          label: column.label,
                          child: value(column.id),
                        ),
                      ),
                    ),
                _menuSlot(context, row, scope, tall: columns == null),
              ],
            ),
          ),
        ),
      ),
    );
  }

  Widget _cell(RepositoryColumn column, Widget child) => column.width == 0
      ? Expanded(
          child: Align(alignment: .centerLeft, child: child),
        )
      : SizedBox(
          width: column.width,
          child: Align(alignment: .centerLeft, child: child),
        );
}
