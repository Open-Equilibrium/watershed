import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../after_build.dart';
import '../agent/read_delay.dart';
import '../controls.dart';
import '../editing/line_field.dart' show inTextField;
import '../menu.dart';
import '../rust/api/history.dart';
import '../rust/api/workspace.dart' show BridgePage, BridgeResource;
import '../session/agents_state.dart' show HostAgent;
import '../session/session_state.dart' show HostThread;
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'follow.dart';
import 'reread.dart';
import 'history_detail.dart';
import 'history_line.dart';
import 'history_ways.dart';
import 'history_words.dart';
import 'lookup.dart';
import 'trash_dialog.dart';
import 'workspaces.dart';
import 'page_icon.dart';
import 'table_view_parts.dart' show MoreMenu;
import 'test_plan.dart' show skippedSteps;
import 'workspace_state.dart';
import '../owns.dart';

const historyWidth = 1080.0;
const _limit = 60;
const _listWidth = 372.0;
const _narrow = 800.0;
const _dayHeight = 34.0;

typedef _Choice = (
  String label,
  Widget? leading,
  bool checked,
  VoidCallback change,
);

const _anyone = '';
const _you = 'you';
const _agents = 'agents';

class const HistoryDialog({
  super.key,
  required final WorkspaceState state,
  required final List<HostAgent> agents,
  required final HistoryShown shown,
  final Workspaces? spaces,
  required final VoidCallback onClose,
  final List<HostThread> threads = const [],
  final ValueChanged<HostThread>? onThread,
}) extends StatefulWidget {
  @override
  State<HistoryDialog> createState() => _HistoryDialogState();
}

class _HistoryDialogState() extends State<HistoryDialog> with ReadDelay, Owns {
  @override
  bool get needsDelay => false;

  var _entries = <BridgeEntry>[];
  var _lines = const <HistoryLine>[];
  Set<String> _trashed = {};
  final _open = <(String, bool)>{};
  late String? _page = widget.shown.page;
  late HistoryShown? _only = widget.shown.block == null ? null : widget.shown;
  var _who = _anyone;
  BridgeOrigin? _origin;
  var _toReview = false;
  var _more = true;
  var _failed = false;
  Future<void>? _reading;
  var _reads = 0;
  var _detailShown = false;
  var _isNarrow = false;
  var _reverting = false;
  ({(String, bool) line, BridgeReverted why})? _refused;
  final _done = <String, BridgeReverted>{};

  late final _detail = own(
    HistoryDetailState(widget.state, onPage: widget.shown.page != null),
  );
  late final _list = own(FocusNode(debugLabel: 'Changes', onKeyEvent: _key));
  late final _beside = own(FocusScopeNode(debugLabel: 'Chosen change'));
  late final _scroll = own(ScrollController());
  final _chosenRow = GlobalKey(debugLabel: 'Chosen change');

  WorkspaceState get _state => widget.state;

  HistoryLine? get _chosen => _detail.line;

  int get _filters => [
    _who != _anyone,
    _origin != null,
    _toReview,
    _only != null,
  ].where((on) => on).length;

  @override
  void initState() {
    super.initState();
    listen(_state.agentWork.knownHosts, _rebuild);
    listen(_list, _rebuild);
    final refresh = Reread(() async {
      if (mounted) await _read(refresh: true);
    });
    own(
      follow(
        _state.workspace,
        const BridgeResource(kind: .history),
      ).listen((_) => unawaited(refresh()), onError: _state.readFailed),
    );
    afterBuild(_list.requestFocus);
  }

  void _rebuild() {
    if (mounted) setState(() {});
  }

  Future<void> _read({bool fresh = false, bool refresh = false}) =>
      (fresh || refresh ? null : _reading) ??
      (_reading = _readPart(fresh, refresh));

  Future<void> _readPart(bool fresh, bool refresh) async {
    final read = ++_reads;
    if (fresh) {
      _entries.clear();
      _lines = const [];
      _choose(null);
    }
    if (_failed) setState(() => _failed = false);
    try {
      final page = _page;
      if (page != null && _state.areaOfPage(page) == null) {
        await _state.rowPages.find(page);
      }
      final entries = refresh ? <BridgeEntry>[] : _entries;
      final last = _entries.lastOrNull;
      bool more;
      do {
        final found = await _state.workspace.history(
          asked: BridgeEntryQuery(
            page: page,
            automation: switch (_who) {
              _anyone || _you || _agents => null,
              final automation => automation,
            },
            origin: _origin,
            block: _only?.block,
            agents: _who == _agents,
            mine: _who == _you,
            toReview: _toReview,
            before: entries.lastOrNull?.cursor,
            limit: _limit,
          ),
        );
        if (!mounted) return;
        if (read != _reads) return await _reading;
        entries.addAll(found.entries);
        more = found.more;
      } while (refresh &&
          more &&
          last != null &&
          (entries.length < _entries.length || entries.last.at > last.at));
      if (fresh || refresh) {
        final trash = await _state.workspace.trash().then<Set<String>>(
          (entries) => {for (final entry in entries) entry.original},
          onError: (Object error) {
            if (mounted && read == _reads) _state.readFailed(error);
            return <String>{};
          },
        );
        if (!mounted) return;
        if (read != _reads) return await _reading;
        _trashed = trash;
      }
      final chosen = _chosen;
      final at = _lines.indexWhere((line) => line.id == chosen?.id);
      final top = refresh ? _chosenTop : null;
      final open = {for (final (action, _) in _open) action};
      _entries = entries;
      _lines = historyLines(entries, folded: page != null && _filters == 0);
      _more = more;
      for (final line in _lines) {
        if (line.entries.any((entry) => open.contains(entry.actions.first))) {
          _open.add(line.id);
        }
      }
      final kept = chosen == null
          ? null
          : _lineFor(chosen.id.$1, inside: !chosen.folded);
      if (_toReview && chosen != null && kept == null) arm();
      _choose(
        kept ?? _lines.elementAtOrNull(at < 0 ? 0 : at) ?? _lines.lastOrNull,
        reveal: fresh,
      );
      if (kept != null && top != null) {
        afterBuild(() {
          if (_chosenTop case final now? when _scroll.offset > 0) {
            _scroll.jumpTo(_scroll.offset + now - top);
          }
        });
      }
      if (refresh &&
          kept != null &&
          _detail.ready &&
          (_detail.newest || _detail.comparing)) {
        _detail.again();
      }
    } on Object catch (error) {
      if (!mounted || read != _reads) return;
      _state.readFailed(error);
      _failed = true;
      _choose(_chosen);
    } finally {
      if (read == _reads) _reading = null;
    }
  }

  void _choose(HistoryLine? line, {bool reveal = false}) {
    final grows =
        line != null &&
        line.folded &&
        line.id == _lines.last.id &&
        _more &&
        !_failed;
    setState(() => unawaited(_detail.choose(line, _page, grows: grows)));
    if (reveal) afterBuild(_revealChosen);
  }

  double? get _chosenTop =>
      switch (_chosenRow.currentContext?.findRenderObject()) {
        final RenderBox row => row.localToGlobal(.zero).dy,
        _ => null,
      };

  void _revealChosen() {
    final row = _chosenRow.currentContext;
    if (row == null) return;
    final box = row.findRenderObject()! as RenderBox;
    box.showOnScreen(
      rect: .fromLTRB(0, -_dayHeight, box.size.width, box.size.height),
    );
  }

  Iterable<HistoryLine> _under(HistoryLine line) => _open.contains(line.id)
      ? line.entries.map((entry) => HistoryLine([entry], inside: true))
      : const [];

  List<HistoryLine> get _rows => [
    for (final line in _lines) ...[line, ..._under(line)],
  ];

  KeyEventResult _key(FocusNode node, KeyEvent event) {
    if (event is KeyUpEvent || inTextField(primaryFocus?.context)) {
      return .ignored;
    }
    final rows = _rows;
    final at = rows.indexWhere((line) => line.id == _chosen?.id);
    final chosen = _chosen;
    if (chosen == null) return .ignored;
    void go(int to) {
      final index = to.clamp(0, rows.length - 1);
      if (index == 0) {
        _scroll.jumpTo(0);
      } else if ((index - at).abs() > 1) {
        _scroll.jumpTo(_scroll.position.maxScrollExtent);
      }
      _choose(rows[index], reveal: true);
    }

    switch (event.logicalKey) {
      case .arrowDown:
        go(at + 1);
      case .arrowUp:
        go(at < 0 ? 0 : at - 1);
      case .home:
        go(0);
      case .end:
        go(rows.length - 1);
      case .arrowRight when chosen.folded && !_open.contains(chosen.id):
        _fold(chosen);
      case .arrowLeft when chosen.inside:
        final fold = _lines.where(
          (line) => line.entries.contains(chosen.first),
        );
        _choose(fold.first, reveal: true);
      case .arrowLeft when _open.contains(chosen.id):
        _fold(chosen);
      case .enter || .space || .numpadEnter:
        _enter();
      default:
        return .ignored;
    }
    return .handled;
  }

  void _enter() {
    setState(() => _detailShown = true);
    afterBuild(_beside.nextFocus);
  }

  void _fold(HistoryLine line) => setState(
    () => _open.contains(line.id) ? _open.remove(line.id) : _open.add(line.id),
  );

  void _toList() {
    setState(() => _detailShown = false);
    afterBuild(() {
      _list.requestFocus();
      _revealChosen();
    });
  }

  void _filter(VoidCallback change) {
    setState(() {
      change();
      _detailShown = false;
    });
    unawaited(_read(fresh: true));
  }

  void _clear() {
    _who = _anyone;
    _origin = null;
    _toReview = false;
    _only = null;
  }

  void _toPage(String? page) {
    _page = page;
    _only = null;
    _detail.show(onPage: page != null);
  }

  Future<HistoryLine?> _find(String action, {required int since}) async {
    BridgeEntry? held() =>
        _entries.where((entry) => entry.actions.contains(action)).firstOrNull;
    if (held() == null) {
      _clear();
      await _read(fresh: true);
    }
    while (mounted && !_failed && held() == null) {
      if (!_more || _entries.last.at.toInt() < since) return null;
      await _read();
    }
    return _lineFor(action, inside: true);
  }

  HistoryLine? _lineFor(String action, {required bool inside}) {
    for (final line in _lines) {
      final entry = line.entries
          .where((entry) => entry.actions.contains(action))
          .firstOrNull;
      if (entry == null) continue;
      if (!line.folded || !inside) return line;
      _open.add(line.id);
      return HistoryLine([entry], inside: true);
    }
    return null;
  }

  Future<void> _revert(HistoryLine line) async {
    if (_reverting) return;
    setState(() {
      _reverting = true;
      _refused = null;
    });
    final actions = [
      for (final entry in line.entries)
        if (entry.purged || entry.revertable && !entry.undone) ...entry.actions,
    ];
    final reverted = await _state.revertChanges(actions, explain: false);
    final refused = reverted?.refused ?? false;
    if (!mounted) {
      if (refused) _state.reportConflict(reverted!);
      return;
    }
    setState(() {
      _reverting = false;
      if (reverted?.action != null) _done[actions.first] = reverted!;
      if (refused) _refused = (line: line.id, why: reverted!);
    });
  }

  void _restoreInstead(HistoryLine line, String shows) {
    final page = _page ?? shows;
    setState(() {
      _toPage(page);
      _clear();
    });
    unawaited(_read(fresh: true).then((_) => _seek(line.actions.first, line)));
    unawaited(_restore(line, page));
  }

  Future<void> _showWholeTurn(HistoryLine line) async {
    setState(() {
      _toPage(null);
      _clear();
    });
    await _read(fresh: true);
    final action = line.actions.first;
    await _find(action, since: line.first.at.toInt());
    if (!mounted) return;
    final whole = _lineFor(action, inside: false);
    if (whole != null) _choose(whole, reveal: true);
  }

  BridgeReverted? _doneWith(HistoryLine? line) =>
      line == null || line.inside || !line.undone
      ? null
      : line.actions.map((action) => _done[action]).nonNulls.firstOrNull;

  HostThread? _threadOf(HistoryLine? line) {
    final turn = line?.turn;
    if (turn == null || widget.onThread == null) return null;
    final host = line!.first.actor.host?.id;
    return widget.threads
        .where((at) => at.environment == host && at.thread.id == turn.thread)
        .firstOrNull;
  }

  Future<void> _seek(String action, HistoryLine since) async {
    final found = await _find(action, since: since.first.at.toInt());
    if (!mounted) return;
    if (found != null) {
      _choose(found, reveal: true);
    } else if (!_failed) {
      _state.report('Liquid did not find this change in History.');
    }
  }

  Future<void> _restore(HistoryLine line, String page) async {
    final restored = await showDialog<bool>(
      context: context,
      builder: (_) => RestoreDialog(state: _state, page: page, line: line),
    );
    if (mounted && restored == true) await _read(fresh: true);
  }

  Future<void> _deleteEarlier(String page) async {
    if (await deleteEarlierVersions(context, _state, page) && mounted) {
      await _read(fresh: true);
    }
  }

  void _showTrash(String action) {
    unawaited(
      showTrash(context, _state, widget.spaces, widget.agents, action: action),
    );
    widget.onClose();
  }

  @override
  Widget build(BuildContext context) => LargeDialog(
    onClose: widget.onClose,
    child: FloatingPanel(
      dialog: true,
      key: const Key('history'),
      width: historyWidth,
      constraints: const .tightFor(height: 680),
      child: Material(
        type: .transparency,
        child: Semantics(
          label: 'History',
          explicitChildNodes: true,
          child: LayoutBuilder(
            builder: (context, box) {
              _isNarrow = box.maxWidth < _narrow;
              final detail = _isNarrow && _detailShown;
              return CallbackShortcuts(
                bindings: {if (detail) const SingleActivator(.escape): _toList},
                child: Column(
                  crossAxisAlignment: .stretch,
                  children: [
                    _head(context, detail: detail),
                    Expanded(
                      child: _isNarrow
                          ? detail
                                ? _right(context)
                                : _left(context)
                          : Row(
                              crossAxisAlignment: .stretch,
                              children: [
                                SizedBox(
                                  width: _listWidth,
                                  child: _left(context),
                                ),
                                VerticalDivider(
                                  width: 1,
                                  color: context.ws.border,
                                ),
                                Expanded(child: _right(context)),
                              ],
                            ),
                    ),
                  ],
                ),
              );
            },
          ),
        ),
      ),
    ),
  );

  Widget _head(BuildContext context, {required bool detail}) {
    final ws = context.ws;
    final only = _only;
    return Container(
      height: 52,
      padding: const .only(left: WsMetrics.space5, right: WsMetrics.space3),
      decoration: ruledBox(ws),
      child: Row(
        spacing: WsMetrics.space1,
        children: [
          if (detail) ...[
            SecondaryButton(
              label: 'All changes',
              icon: LucideIcons.arrowLeft,
              onPressed: _toList,
            ),
            const Spacer(),
          ] else ...[
            Expanded(
              child: Row(
                spacing: WsMetrics.space1,
                children: [
                  Text(
                    'History',
                    style: TextStyle(
                      fontSize: WsMetrics.fsProse,
                      fontWeight: WsMetrics.fwSemibold,
                      color: ws.text,
                    ),
                  ),
                  Text(
                    '·',
                    semanticsLabel: '',
                    style: TextStyle(color: ws.textFaint),
                  ),
                  Flexible(child: _pageMenu()),
                  if (only != null && !_isNarrow)
                    Flexible(
                      child: GhostButton(
                        key: const Key('filter block'),
                        label: 'Only “${titled(only.name)}”',
                        icon: LucideIcons.x,
                        on: true,
                        onPressed: () => _filter(() => _only = null),
                      ),
                    ),
                ],
              ),
            ),
            if (_isNarrow)
              _filterMenu()
            else ...[
              _pick('actor', [_people], on: _who != _anyone),
              _pick('origin', [_origins], on: _origin != null),
              GhostButton(
                key: const Key('filter to review'),
                label: 'To review',
                on: _toReview,
                onPressed: () => _filter(() => _toReview = !_toReview),
              ),
            ],
          ],
          if (_page case final page? when !detail)
            MoreMenu(
              key: const Key('page history actions'),
              items: [
                (
                  LucideIcons.trash,
                  'Delete earlier versions…',
                  () => unawaited(_deleteEarlier(page)),
                ),
              ],
            ),
          LiquidIconButton(
            icon: LucideIcons.x,
            tooltip: 'Close',
            onPressed: widget.onClose,
          ),
        ],
      ),
    );
  }

  Widget _pick(
    String name,
    List<List<_Choice>> groups, {
    String? label,
    bool on = false,
    IconData? icon,
    TextStyle? style,
  }) => MenuButton<VoidCallback>(
    key: Key('filter $name'),
    onSelected: _filter,
    fromChecked: true,
    entries: (choose) => [
      for (final (at, group) in groups.indexed) ...[
        if (at > 0) const MenuDivider(),
        for (final (label, leading, checked, change) in group)
          MenuRow(
            label: label,
            leading: leading,
            checked: checked,
            onTap: () => choose(change),
          ),
      ],
    ],
    trigger: (open) => GhostButton(
      label: label ?? groups.single.firstWhere((choice) => choice.$3).$1,
      icon: icon,
      style: style,
      on: on,
      menu: true,
      onPressed: open!,
    ),
  );

  Widget _pageMenu() {
    final page = _page;
    return _pick(
      'page',
      [
        [('All Pages', null, page == null, () => _toPage(null))],
        [
          for (final area in _state.areas.value)
            for (final BridgePage(:id, :title, :icon)
                in _state.pages(area.id).value)
              (titled(title), PageIcon(icon), id == page, () => _toPage(id)),
        ],
      ],
      label: page == null ? 'All Pages' : titled(_state.titleOf(page)),
      style: TextStyle(
        fontSize: WsMetrics.fsProse,
        fontWeight: WsMetrics.fwRegular,
        color: context.ws.text,
      ),
    );
  }

  Widget _filterMenu() => _pick(
    'all',
    [
      [
        if (_only case final only?)
          ('Only “${titled(only.name)}”', null, true, () => _only = null),
        ('To review', null, _toReview, () => _toReview = !_toReview),
      ],
      _people,
      _origins,
    ],
    label: _filters == 0 ? 'Filter' : 'Filter: $_filters',
    icon: LucideIcons.listFilter,
    on: _filters > 0,
  );

  List<_Choice> get _people => [
    for (final (id, name) in [
      (_anyone, 'Anyone'),
      (_you, 'You'),
      (_agents, 'Agents'),
      for (final automation in _state.automations.value)
        if (automation.template == null) (automation.id, automation.setup.name),
    ])
      (name, null, _who == id, () => _who = id),
  ];

  List<_Choice> get _origins => [
    for (final origin in [null, ...BridgeOrigin.values])
      (
        origin == null ? 'Any origin' : originName(origin),
        null,
        _origin == origin,
        () => _origin = origin,
      ),
  ];

  Widget _left(BuildContext context) => Focus(
    focusNode: _list,
    child: ColoredBox(
      color: context.ws.glassOpaque,
      child: _lines.isEmpty ? _none(context) : _changesByDay(context),
    ),
  );

  Widget _none(BuildContext context) {
    if (_failed) {
      return HistoryProblem(
        'Liquid could not read the History.',
        again: () => unawaited(_read(fresh: true)),
      );
    }
    if (_more || _reading != null) return const Center(child: LoadingRow());
    if (_filters > 0) {
      return HistoryProblem(
        'No results',
        label: 'Clear filters',
        again: () => _filter(_clear),
      );
    }
    return Center(
      child: Text('No changes yet', style: compactStyle(context.ws.textMuted)),
    );
  }

  Widget _changesByDay(BuildContext context) {
    final now = DateTime.now();
    final days = <String, List<HistoryLine>>{};
    for (final line in _lines) {
      days.putIfAbsent(dayOf(timeOf(line.first), now), () => []).addAll([
        line,
        ..._under(line),
      ]);
    }
    final gone = {
      for (final host in _state.agentWork.knownHosts.value.linked)
        if (!host.linked) host.id,
    };
    return CustomScrollView(
      key: const Key('history changes'),
      controller: _scroll,
      slivers: [
        for (final MapEntry(key: day, value: rows) in days.entries)
          SliverPadding(
            padding: const .symmetric(horizontal: WsMetrics.space2),
            sliver: SliverMainAxisGroup(
              slivers: [
                PinnedHeaderSliver(child: _day(context, day)),
                SliverPadding(
                  padding: const .symmetric(vertical: 4),
                  sliver: SliverList.builder(
                    itemCount: rows.length,
                    itemBuilder: (context, at) => _change(rows[at], gone),
                  ),
                ),
              ],
            ),
          ),
        if (_more)
          SliverLayoutBuilder(
            builder: (context, sliver) => SliverToBoxAdapter(
              child: sliver.remainingCacheExtent > 0 ? _older() : null,
            ),
          ),
      ],
    );
  }

  Widget _older() {
    if (_failed) {
      return HistoryProblem(
        'Liquid could not read the History.',
        again: () => unawaited(_read()),
      );
    }
    afterBuild(() => unawaited(_read()));
    return const LoadingRow();
  }

  Widget _day(BuildContext context, String day) => Container(
    height: _dayHeight,
    alignment: .bottomLeft,
    padding: const .fromLTRB(
      WsMetrics.space3,
      0,
      WsMetrics.space3,
      WsMetrics.space2,
    ),
    color: context.ws.glassOpaque,
    child: Semantics(
      header: true,
      child: Text(day, style: smallStyle(context.ws.textFaint)),
    ),
  );

  Widget _change(HistoryLine line, Set<String> gone) {
    final entry = line.first;
    final chosen = line.id == _chosen?.id;
    return HistoryRow(
      key: chosen ? _chosenRow : ValueKey(line.id),
      line: line,
      by: [
        byLine(_state, entry, widget.agents),
        if (entry.origin != .app) originName(entry.origin),
        if (entry.skipped.isNotEmpty) skippedSteps(entry.skipped.length),
      ].join(' · '),
      hostId: switch (entry.actor.host) {
        final host? when gone.contains(host.id) => host.id,
        _ => null,
      },
      review: line.undone || line.inside && entry.toReview
          ? null
          : reviewOf(_state, line.reviewed, widget.agents),
      chosen: chosen,
      focused: chosen && _list.hasPrimaryFocus,
      open: line.folded ? _open.contains(line.id) : null,
      onTap: () {
        _list.requestFocus();
        _choose(line);
        if (_isNarrow) _enter();
      },
      onFold: () => _fold(line),
    );
  }

  Widget _right(BuildContext context) => FocusScope(
    node: _beside,
    child: ColoredBox(
      color: context.ws.card,
      child: HistoryDetail(
        detail: _detail,
        agents: widget.agents,
        state: _state,
        onKeep: (line) => decided(
          () => unawaited(
            _state.keep([for (final entry in line.toReview) ...entry.actions]),
          ),
        ),
        reverting: _reverting,
        reverted: _doneWith(_chosen),
        refused: _refused?.line == _chosen?.id ? _refused?.why : null,
        onLater: (line, later) => unawaited(_seek(later, line)),
        onRestoreInstead: _restoreInstead,
        onRevert: (line) => decided(() => unawaited(_revert(line))),
        onRestore: (line, page) => unawaited(_restore(line, page)),
        trashed: _trashed,
        onShowTrash: _showTrash,
        onWholeTurn: (line) => unawaited(_showWholeTurn(line)),
        thread: _threadOf(_chosen),
        onThread: widget.onThread,
      ),
    ),
  );
}
