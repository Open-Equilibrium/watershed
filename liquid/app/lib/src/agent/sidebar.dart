import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../controls.dart';
import '../text.dart';
import '../format.dart';
import '../menu.dart';
import '../rust/api/session.dart';
import '../session/projects.dart';
import '../session/session_state.dart';
import '../shortcuts/keymap.dart';
import '../theme/icons.dart';
import '../theme/logo.dart';
import '../theme/machine_icon.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/workspace_switcher.dart';
import '../workspace/workspaces.dart';
import '../workspace/explorer.dart';
import '../workspace/workspace_state.dart';
import 'agents_section.dart';
import 'custom_snooze_dialog.dart';
import 'statistics_chart.dart';
import 'move_thread_dialog.dart';
import 'session_menus.dart';
import '../settings/snooze_options.dart';
import 'thread_list.dart';

class SessionTitle extends StatefulWidget {
  const SessionTitle({super.key, required this.state, this.style});

  final SessionState state;
  final TextStyle? style;

  @override
  State<SessionTitle> createState() => _SessionTitleState();
}

class _SessionTitleState extends State<SessionTitle> {
  final _field = TextEditingController();
  var _renaming = false;

  @override
  void initState() {
    super.initState();
    widget.state.renaming.addListener(_renameRequested);
  }

  @override
  void dispose() {
    widget.state.renaming.removeListener(_renameRequested);
    _field.dispose();
    super.dispose();
  }

  void _renameRequested() {
    if (!widget.state.renaming.value) return;
    widget.state.renaming.value = false;
    _begin();
  }

  void _begin() {
    final title = widget.state.sessionTitle.value ?? '';
    writeText(
      _field,
      TextEditingValue(
        text: title,
        selection: TextSelection.collapsed(offset: title.length),
      ),
    );
    setState(() => _renaming = true);
  }

  void _save() {
    final title = _field.text.trim();
    setState(() => _renaming = false);
    if (title.isNotEmpty && title != widget.state.sessionTitle.value) {
      unawaited(widget.state.renameSession(title));
    }
  }

  @override
  Widget build(BuildContext context) {
    if (_renaming) {
      return CallbackShortcuts(
        bindings: {
          const SingleActivator(LogicalKeyboardKey.escape): () =>
              setState(() => _renaming = false),
        },
        child: TextField(
          key: const Key('rename field'),
          controller: _field,
          autofocus: true,
          style: widget.style,
          decoration: const InputDecoration.collapsed(hintText: 'Thread name'),
          onSubmitted: (_) => _save(),
        ),
      );
    }
    return GestureDetector(
      key: const Key('session title'),
      behavior: HitTestBehavior.opaque,
      onDoubleTap: widget.state.session == null ? null : _begin,
      child: ValueListenableBuilder(
        valueListenable: widget.state.sessionTitle,
        builder: (context, title, _) => Text(
          title ?? 'New thread',
          maxLines: 1,
          overflow: TextOverflow.ellipsis,
          style: widget.style,
        ),
      ),
    );
  }
}

final _noPage = ValueNotifier<OpenPage?>(null);

class Sidebar extends StatelessWidget {
  const Sidebar({
    super.key,
    this.state,
    this.workspace,
    this.workspaceProblem,
    this.workspaces,
    this.agentProblem,
    this.onSettings,
    this.onPullRequests,
    this.onIssues,
    this.onUsage,
    this.onWorkflows,
    this.onAutomations,
    this.onHistory,
    this.onSearch,
    this.onNewSession,
    this.onNewBuiltInThread,
    this.onShowSession,
    this.onMove,
  });

  final SessionState? state;

  final WorkspaceState? workspace;
  final String? workspaceProblem;

  final Workspaces? workspaces;

  final String? agentProblem;
  final VoidCallback? onSettings;

  final VoidCallback? onPullRequests;
  final VoidCallback? onIssues;
  final VoidCallback? onUsage;
  final VoidCallback? onWorkflows;

  final VoidCallback? onAutomations;

  final VoidCallback? onHistory;

  final VoidCallback? onSearch;

  final VoidCallback? onNewSession;

  final VoidCallback? onNewBuiltInThread;

  final VoidCallback? onShowSession;

  final void Function(HostThread listed)? onMove;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      width: WsMetrics.widthSide,
      decoration: BoxDecoration(
        color: ws.subtle,
        border: Border(right: BorderSide(color: ws.border)),
      ),
      padding: const EdgeInsets.fromLTRB(
        WsMetrics.space3,
        WsMetrics.space5,
        WsMetrics.space3,
        WsMetrics.space4,
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          if (workspace != null || workspaces != null)
            WorkspaceSwitcher(
              key: ValueKey((workspace, workspaces)),
              state: workspace,
              workspaces: workspaces,
            )
          else
            Padding(
              padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space3),
              child: Row(
                children: [
                  const LiquidMark(),
                  const SizedBox(width: WsMetrics.space3),
                  Text(
                    'Liquid',
                    style: Theme.of(context).textTheme.labelMedium
                        ?.copyWith(fontWeight: WsMetrics.fwSemibold),
                  ),
                ],
              ),
            ),
          const SizedBox(height: WsMetrics.space3),
          if (onSearch case final search?)
            InkWell(
              key: const Key('sidebar search'),
              borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
              onTap: search,
              child: Padding(
                padding: const EdgeInsets.symmetric(
                  horizontal: WsMetrics.space3,
                  vertical: WsMetrics.space2,
                ),
                child: Row(
                  children: [
                    Icon(LucideIcons.search, size: 14, color: ws.textFaint),
                    const SizedBox(width: WsMetrics.space2),
                    Expanded(
                      child: Text(
                        'Search or run a command',
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: TextStyle(
                          fontSize: WsMetrics.fsCompact,
                          color: ws.textMuted,
                        ),
                      ),
                    ),
                    Text(
                      Keymap.of(context).label(Command.powerBar),
                      style: TextStyle(
                        fontSize: WsMetrics.fsSmall,
                        color: ws.textFaint,
                      ),
                    ),
                  ],
                ),
              ),
            ),
          Expanded(
            child: Material(
              type: MaterialType.transparency,
              child: CustomScrollView(
                slivers: [
                  if (workspace case final workspace?)
                    Explorer(state: workspace),
                  SliverToBoxAdapter(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.stretch,
                      children: [
                        if (workspaceProblem case final problem?)
                          Padding(
                            padding: const EdgeInsets.only(
                              top: WsMetrics.space3,
                            ),
                            child: WarningNotice(problem),
                          ),
                        if (agentProblem case final problem?)
                          Padding(
                            padding: const EdgeInsets.only(
                              top: WsMetrics.space3,
                            ),
                            child: WarningNotice(problem),
                          ),
                        if (state case final state?)
                          ListenableBuilder(
                            listenable: state.hostProblems,
                            builder: (context, _) => Column(
                              crossAxisAlignment: CrossAxisAlignment.stretch,
                              children: [
                                for (final problem
                                    in state.hostProblems.value.values)
                                  Padding(
                                    padding: const EdgeInsets.only(
                                      top: WsMetrics.space3,
                                    ),
                                    child: WarningNotice(problem),
                                  ),
                              ],
                            ),
                          ),
                        if (workspace case final workspace?)
                          ListenableBuilder(
                            listenable: Listenable.merge([
                              workspace.problem,
                              workspace.open,
                            ]),
                            builder: (context, _) => switch ((
                              workspace.problem.value,
                              workspace.open.value,
                            )) {
                              (final problem?, null) => Padding(
                                padding: const EdgeInsets.only(
                                  top: WsMetrics.space3,
                                ),
                                child: WarningNotice(problem, danger: true),
                              ),
                              _ => const SizedBox.shrink(),
                            },
                          ),
                        if (state case final state?)
                          AgentsSection(
                            state: state,
                            onShow: onShowSession,
                            onMove: onMove,
                          ),
                        SidebarHeading(
                          'Threads',
                          trailing: switch (onNewSession) {
                            final onNew? => _NewThreadButton(
                              onNew: onNew,
                              onBuiltIn: onNewBuiltInThread ?? onNew,
                            ),
                            null => null,
                          },
                        ),
                        if (state case final state?)
                          _ThreadList(
                            state: state,
                            workspace: workspace,
                            onShow: onShowSession,
                            onMove: onMove,
                          ),
                      ],
                    ),
                  ),
                ],
              ),
            ),
          ),
          if (onPullRequests case final onPullRequests?)
            _FootRow(
              key: const Key('sidebar pull requests'),
              icon: LucideIcons.gitPullRequest,
              label: 'Pull requests',
              onTap: onPullRequests,
            ),
          if (onIssues case final onIssues?)
            _FootRow(
              key: const Key('sidebar issues'),
              icon: LucideIcons.circleDot,
              label: 'Issues',
              onTap: onIssues,
            ),
          if (onUsage case final onUsage?)
            _FootRow(
              key: const Key('sidebar usage'),
              icon: LucideIcons.barChart3,
              label: 'Usage',
              onTap: onUsage,
            ),
          if (onWorkflows case final onWorkflows?)
            _FootRow(
              key: const Key('sidebar workflows'),
              icon: LucideIcons.gitBranch,
              label: 'Workflows',
              onTap: onWorkflows,
            ),
          if ((workspace, onAutomations) case (
            final workspace?,
            final onAutomations?,
          ))
            ValueListenableBuilder(
              valueListenable: workspace.automations,
              builder: (context, automations, _) {
                final attention = automations
                    .where((automation) => automation.attention != null)
                    .length;
                return _FootRow(
                  key: const Key('sidebar automations'),
                  icon: LucideIcons.zap,
                  label: 'Automations',
                  onTap: onAutomations,
                  trailing: attention == 0
                      ? null
                      : Row(
                          mainAxisSize: MainAxisSize.min,
                          spacing: WsMetrics.space1,
                          children: [
                            Icon(
                              LucideIcons.triangleAlert,
                              size: 12,
                              color: ws.warning,
                            ),
                            Text(
                              '$attention',
                              style: TextStyle(
                                fontSize: WsMetrics.fsSmall,
                                color: ws.warning,
                              ),
                            ),
                          ],
                        ),
                );
              },
            ),
          if (onHistory case final onHistory?)
            _FootRow(
              key: const Key('sidebar history'),
              icon: LucideIcons.clock,
              label: 'History',
              onTap: onHistory,
            ),
          if (onSettings case final onSettings?)
            _FootRow(
              icon: LucideIcons.settings,
              label: 'Settings',
              onTap: onSettings,
              trailing: Hint(Keymap.of(context).label(Command.settings)),
            ),
        ],
      ),
    );
  }
}

class _FootRow extends StatelessWidget {
  const _FootRow({
    super.key,
    required this.icon,
    required this.label,
    required this.onTap,
    this.trailing,
  });

  final IconData icon;
  final String label;
  final VoidCallback onTap;
  final Widget? trailing;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Material(
      type: MaterialType.transparency,
      child: Tooltip(
        message: label,
        child: Shortcuts(
          shortcuts: activateKeys,
          child: InkWell(
            onTap: onTap,
            borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
            child: Container(
              height: WsMetrics.rowSide,
              padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space3),
              child: Row(
                children: [
                  Icon(icon, size: 14, color: ws.textMuted),
                  const SizedBox(width: WsMetrics.space3),
                  Expanded(
                    child: Text(label, style: TextStyle(color: ws.textMuted)),
                  ),
                  ?trailing,
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}

class _NewThreadButton extends StatelessWidget {
  const _NewThreadButton({required this.onNew, required this.onBuiltIn});

  final VoidCallback onNew;
  final VoidCallback onBuiltIn;

  @override
  Widget build(BuildContext context) => MenuButton<bool>(
    key: const Key('new-thread'),
    icon: LucideIcons.plus,
    tooltip: 'New thread',
    entries: (choose) => [
      MenuRow(label: 'New thread', onTap: () => choose(false)),
      MenuRow(label: 'New thread with Liquid AI', onTap: () => choose(true)),
    ],
    onSelected: (builtIn) => builtIn ? onBuiltIn() : onNew(),
  );
}

List<HostThread> _visibleThreads(SessionState state) {
  final agentThreads = state.agents.threads;
  return [
    for (final listed in state.recent.value)
      if (!listed.thread.archived && !agentThreads.contains(listed.thread.id))
        listed,
  ];
}

List<HostThread> sidebarThreads(SessionState state) =>
    partitionThreads(_visibleThreads(state), state.clock()).ordered;

const _settledInitialCount = 10;
const _settledPageCount = 25;

class _ThreadList extends StatefulWidget {
  const _ThreadList({
    required this.state,
    required this.workspace,
    required this.onShow,
    this.onMove,
  });

  final SessionState state;
  final WorkspaceState? workspace;
  final VoidCallback? onShow;
  final void Function(HostThread listed)? onMove;

  @override
  State<_ThreadList> createState() => _ThreadListState();
}

class _ThreadListState extends State<_ThreadList> {
  final _search = TextEditingController();
  final _collapsed = {
    ThreadSection.working,
    ThreadSection.snoozed,
    ThreadSection.settled,
  };
  var _settledShown = _settledInitialCount;
  Timer? _minute;
  Timer? _typing;
  Map<String, String> _messages = const {};

  @override
  void initState() {
    super.initState();
    _minute = Timer.periodic(const Duration(minutes: 1), (_) {
      if (mounted) setState(() {});
    });
  }

  @override
  void dispose() {
    _minute?.cancel();
    _typing?.cancel();
    _search.dispose();
    super.dispose();
  }

  void _typed(String text) {
    _typing?.cancel();
    final query = text.trim();
    setState(() => _messages = const {});
    if (query.length < 2) return;
    _typing = Timer(const Duration(milliseconds: 250), () async {
      final found = await widget.state.searchMessages(query);
      if (mounted && _search.text.trim() == query) {
        setState(() => _messages = found);
      }
    });
  }

  void _clearSearch() {
    writeText(_search, TextEditingValue.empty);
    _typed('');
  }

  void _toggle(ThreadSection section) => setState(() {
    if (!_collapsed.remove(section)) _collapsed.add(section);
  });

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([
      widget.state.recent,
      widget.state.sessionTitle,
      widget.state.status,
      widget.state.request,
      widget.state.agents.list,
      widget.state.snoozePresets,
      widget.workspace?.open ?? _noPage,
    ]),
    builder: (context, _) {
      final visible = _visibleThreads(widget.state);
      final query = _search.text.trim();
      return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _ThreadSearch(
            controller: _search,
            onChanged: _typed,
            onClear: _clearSearch,
          ),
          if (query.isNotEmpty)
            ..._results(visible, query)
          else if (visible.isEmpty)
            const _NoThreads()
          else
            ..._sections(visible),
        ],
      );
    },
  );

  List<Widget> _results(List<HostThread> visible, String query) {
    final needle = query.toLowerCase();
    bool titled(HostThread listed) =>
        listed.thread.title.toLowerCase().contains(needle) ||
        (listed.thread.branch ?? '').toLowerCase().contains(needle) ||
        projectName(listed.root).toLowerCase().contains(needle);
    final titles = visible.where(titled).toList();
    final messages = [
      for (final listed in visible)
        if (!titled(listed) && _messages[listed.thread.id] != null)
          (listed, _messages[listed.thread.id]!),
    ];
    if (titles.isEmpty && messages.isEmpty) {
      return [
        Padding(
          padding: const EdgeInsets.symmetric(
            horizontal: WsMetrics.space3,
            vertical: WsMetrics.space2,
          ),
          child: Text(
            'No results',
            style: TextStyle(color: context.ws.textFaint),
          ),
        ),
      ];
    }
    return [
      for (final listed in titles) _card(listed),
      for (final (listed, snippet) in messages) _card(listed, snippet: snippet),
    ];
  }

  List<Widget> _sections(List<HostThread> visible) {
    final state = widget.state;
    final now = state.clock();
    final list = partitionThreads(visible, now);
    final open = widget.workspace?.open.value == null;
    bool isOpen(HostThread listed) =>
        state.session != null &&
        listed.thread.id == state.session!.id &&
        listed.address == state.sessionAddress;
    List<HostThread> shelf(ThreadSection section, List<HostThread> rows) =>
        _collapsed.contains(section) ? rows.where(isOpen).toList() : rows;

    final settled = list.settled.length <= _settledShown
        ? list.settled
        : [
            ...list.settled.take(_settledShown),
            ...list.settled.skip(_settledShown).where(isOpen),
          ];
    final hiddenSettled = list.settled.length - settled.length;
    Widget card(HostThread listed) => _card(listed, now: now, open: open);

    return [
      for (final (index, listed) in list.pinned.indexed)
        _dragRow(listed, card(listed), list.pinned, index, pinned: true),
      for (final (index, listed) in list.active.indexed)
        _dragRow(listed, card(listed), list.active, index, pinned: false),
      if (list.working.isNotEmpty) ...[
        _ShelfHeader(
          key: const Key('shelf-working'),
          label: 'Working',
          count: list.working.length,
          expanded: !_collapsed.contains(ThreadSection.working),
          onTap: () => _toggle(ThreadSection.working),
        ),
        for (final listed in shelf(ThreadSection.working, list.working))
          card(listed),
      ],
      if (list.snoozed.isNotEmpty) ...[
        _ShelfHeader(
          key: const Key('shelf-snoozed'),
          label: 'Snoozed',
          count: list.snoozed.length,
          expanded: !_collapsed.contains(ThreadSection.snoozed),
          onTap: () => _toggle(ThreadSection.snoozed),
        ),
        for (final listed in shelf(ThreadSection.snoozed, list.snoozed))
          _dragSource(listed, card(listed)),
      ],
      DragTarget<HostThread>(
        onWillAcceptWithDetails: (details) =>
            !details.data.thread.placement.settled,
        onAcceptWithDetails: (details) =>
            unawaited(_changeFor(details.data, BridgeThreadChange.settle)),
        builder: (context, candidates, _) => _DropLine(
          shown: candidates.isNotEmpty,
          child: _ShelfHeader(
            key: const Key('shelf-settled'),
            label: 'Settled',
            count: list.settled.length,
            expanded: !_collapsed.contains(ThreadSection.settled),
            onTap: () => _toggle(ThreadSection.settled),
          ),
        ),
      ),
      if (_collapsed.contains(ThreadSection.settled))
        for (final listed in shelf(ThreadSection.settled, list.settled))
          _dragSource(listed, card(listed))
      else ...[
        for (final listed in settled) _dragSource(listed, card(listed)),
        if (hiddenSettled > 0)
          _ShowMore(
            label:
                'Show ${hiddenSettled < _settledPageCount ? hiddenSettled : _settledPageCount} more',
            onTap: () => setState(() => _settledShown += _settledPageCount),
          ),
      ],
    ];
  }

  Future<bool> _changeFor(HostThread listed, BridgeThreadChange change) =>
      widget.state.changeThread(
        address: listed.address,
        root: listed.root,
        id: listed.thread.id,
        change: change,
      );

  String _keyOf(HostThread listed, {required bool pinned}) => pinned
      ? listed.thread.placement.pinOrderKey ?? ''
      : listed.thread.placement.activeOrderKey;

  Future<void> _drop(
    HostThread dragged,
    List<HostThread> rows,
    int index, {
    required bool pinned,
  }) async {
    final others = [
      for (final row in rows)
        if (row.thread.id != dragged.thread.id ||
            row.address != dragged.address)
          row,
    ];
    final target = rows[index];
    final at = others.indexOf(target);
    final before = at > 0 ? _keyOf(others[at - 1], pinned: pinned) : null;
    final after = _keyOf(target, pinned: pinned);
    final placement = dragged.thread.placement;
    final now = widget.state.clock().millisecondsSinceEpoch;
    final snoozed =
        (placement.snoozedUntilMs ?? 0) > now && !placement.raisedHand;
    final steps = [
      if (placement.settled) BridgeThreadChange.unsettle,
      if (snoozed) BridgeThreadChange.unsnooze,
      if (pinned != placement.pinned)
        pinned ? BridgeThreadChange.pin : BridgeThreadChange.unpin,
    ];
    for (final step in steps) {
      if (!await _changeFor(dragged, step)) return;
    }
    await widget.state.reorderThread(
      address: dragged.address,
      root: dragged.root,
      id: dragged.thread.id,
      pinned: pinned,
      before: before == '' ? null : before,
      after: after == '' ? null : after,
    );
  }

  Widget _dragSource(HostThread listed, Widget card, {Widget? child}) =>
      Draggable<HostThread>(
        key: Key('drag ${listed.thread.id}'),
        data: listed,
        affinity: Axis.vertical,
        feedback: Material(
          color: Colors.transparent,
          child: SizedBox(
            width: 240,
            child: Opacity(opacity: 0.85, child: card),
          ),
        ),
        childWhenDragging: Opacity(opacity: 0.4, child: card),
        child: child ?? card,
      );

  Widget _dragRow(
    HostThread listed,
    Widget card,
    List<HostThread> rows,
    int index, {
    required bool pinned,
  }) => _dragSource(
    listed,
    card,
    child: DragTarget<HostThread>(
      onWillAcceptWithDetails: (details) =>
          details.data.thread.id != listed.thread.id ||
          details.data.address != listed.address,
      onAcceptWithDetails: (details) =>
          unawaited(_drop(details.data, rows, index, pinned: pinned)),
      builder: (context, candidates, _) =>
          _DropLine(shown: candidates.isNotEmpty, child: card),
    ),
  );

  Widget _card(
    HostThread listed, {
    DateTime? now,
    bool open = true,
    String? snippet,
  }) => _ThreadCard(
    state: widget.state,
    listed: listed,
    now: now ?? widget.state.clock(),
    selected:
        open &&
        widget.state.session?.id == listed.thread.id &&
        widget.state.sessionAddress == listed.address,
    snippet: snippet,
    onShow: widget.onShow,
    onMove: widget.onMove,
  );
}

class _ThreadSearch extends StatelessWidget {
  const _ThreadSearch({
    required this.controller,
    required this.onChanged,
    required this.onClear,
  });

  final TextEditingController controller;
  final ValueChanged<String> onChanged;
  final VoidCallback onClear;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Padding(
      padding: const EdgeInsets.only(bottom: WsMetrics.space2),
      child: CallbackShortcuts(
        bindings: {const SingleActivator(LogicalKeyboardKey.escape): onClear},
        child: TextField(
          key: const Key('thread search'),
          controller: controller,
          onChanged: onChanged,
          style: TextStyle(fontSize: WsMetrics.fsCompact),
          decoration: InputDecoration(
            isDense: true,
            hintText: 'Search threads',
            hintStyle: TextStyle(color: ws.textFaint),
            prefixIcon: Icon(LucideIcons.search, size: 14, color: ws.textFaint),
            prefixIconConstraints: const BoxConstraints(minWidth: 30),
            border: InputBorder.none,
          ),
        ),
      ),
    );
  }
}

class _NoThreads extends StatelessWidget {
  const _NoThreads();

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.symmetric(
      horizontal: WsMetrics.space3,
      vertical: WsMetrics.space2,
    ),
    child: Text(
      'No threads yet',
      style: TextStyle(
        color: context.ws.textFaint,
        fontSize: WsMetrics.fsSmall,
      ),
    ),
  );
}

class _DropLine extends StatelessWidget {
  const _DropLine({required this.shown, required this.child});

  final bool shown;
  final Widget child;

  @override
  Widget build(BuildContext context) => DecoratedBox(
    decoration: BoxDecoration(
      border: Border(
        top: BorderSide(
          color: shown ? context.ws.accent : Colors.transparent,
          width: 2,
        ),
      ),
    ),
    child: child,
  );
}

class _ShelfHeader extends StatelessWidget {
  const _ShelfHeader({
    super.key,
    required this.label,
    required this.count,
    required this.expanded,
    required this.onTap,
  });

  final String label;
  final int count;
  final bool expanded;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Shortcuts(
      shortcuts: activateKeys,
      child: InkWell(
        onTap: onTap,
        borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
        child: Container(
          height: WsMetrics.rowSide,
          padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space3),
          child: Row(
            children: [
              Icon(
                expanded ? LucideIcons.chevronDown : LucideIcons.chevronRight,
                size: 12,
                color: ws.textMuted,
              ),
              const SizedBox(width: WsMetrics.space2),
              Text(
                label,
                style: TextStyle(
                  color: ws.textMuted,
                  fontSize: WsMetrics.fsSmall,
                  fontWeight: WsMetrics.fwMedium,
                ),
              ),
              const Spacer(),
              Text(
                '$count',
                style: TextStyle(
                  color: ws.textFaint,
                  fontSize: WsMetrics.fsSmall,
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class _ShowMore extends StatelessWidget {
  const _ShowMore({required this.label, required this.onTap});

  final String label;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) => Shortcuts(
    shortcuts: activateKeys,
    child: InkWell(
      onTap: onTap,
      borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
      child: Container(
        height: WsMetrics.rowSide,
        padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space3),
        child: Align(
          alignment: Alignment.centerLeft,
          child: Text(
            label,
            style: TextStyle(
              color: context.ws.textMuted,
              fontSize: WsMetrics.fsSmall,
            ),
          ),
        ),
      ),
    ),
  );
}

enum _StateWord {
  none,
  working,
  approval,
  input,
  settingUp,
  waiting,
  failed,
  done,
}

_StateWord _stateWord(SessionState state, HostThread listed) {
  final open =
      listed.thread.id == state.session?.id &&
      listed.address == state.sessionAddress;
  if (open) {
    final request = state.request.value;
    if (request?.approval != null) return _StateWord.approval;
    if (request != null) return _StateWord.input;
    if (state.status.value == RunStatus.running) return _StateWord.working;
  }
  return switch (listed.thread.state) {
    BridgeThreadState.pendingApproval => _StateWord.approval,
    BridgeThreadState.awaitingInput => _StateWord.input,
    BridgeThreadState.working => _StateWord.working,
    BridgeThreadState.connecting => _StateWord.settingUp,
    BridgeThreadState.waiting => _StateWord.waiting,
    BridgeThreadState.failed => _StateWord.failed,
    BridgeThreadState.completed => _StateWord.done,
    null when listed.thread.running => _StateWord.working,
    null => _StateWord.none,
  };
}

class _ThreadCard extends StatelessWidget {
  const _ThreadCard({
    required this.state,
    required this.listed,
    required this.now,
    required this.selected,
    required this.onShow,
    this.onMove,
    this.snippet,
  });

  final SessionState state;
  final HostThread listed;
  final DateTime now;
  final bool selected;
  final VoidCallback? onShow;
  final void Function(HostThread listed)? onMove;

  final String? snippet;

  BridgeThreadSummary get thread => listed.thread;

  BridgeThreadPlacement get placement => thread.placement;

  bool get _snoozed {
    final until = placement.snoozedUntilMs;
    return until != null &&
        until > now.millisecondsSinceEpoch &&
        !placement.raisedHand;
  }

  void _change(BridgeThreadChange change) => unawaited(
    state.changeThread(
      address: listed.address,
      root: listed.root,
      id: thread.id,
      change: change,
    ),
  );

  void _rename() {
    final open =
        state.session?.id == thread.id &&
        state.sessionAddress == listed.address;
    if (open) {
      state.renaming.value = true;
      return;
    }
    unawaited(
      state.open(thread.id, address: listed.address, root: listed.root).then((
        attached,
      ) {
        if (attached) state.renaming.value = true;
      }),
    );
    onShow?.call();
  }

  Future<void> _customSnooze(BuildContext context) async {
    final wake = await showCustomSnooze(context, now);
    if (wake == null) return;
    await state.snoozeThread(
      address: listed.address,
      root: listed.root,
      id: thread.id,
      until: wake,
    );
  }

  void _copy(String text) =>
      unawaited(Clipboard.setData(ClipboardData(text: text)));

  List<RowAction?> _actions(BuildContext context) {
    final presets = snoozeMenu(
      state.snoozePresets.value ?? defaultSnoozePresets,
      now,
    );
    final waiting =
        thread.state == BridgeThreadState.pendingApproval ||
        thread.state == BridgeThreadState.awaitingInput;
    return [
      RowAction(
        placement.pinned ? 'Unpin thread' : 'Pin thread',
        () => _change(
          placement.pinned ? BridgeThreadChange.unpin : BridgeThreadChange.pin,
        ),
      ),
      RowAction(
        placement.settled ? 'Un-settle thread' : 'Settle thread',
        () => _change(
          placement.settled
              ? BridgeThreadChange.unsettle
              : BridgeThreadChange.settle,
        ),
      ),
      if (_snoozed)
        RowAction('Wake thread', () => _change(BridgeThreadChange.unsnooze))
      else if (waiting)
        const RowAction(
          'Snooze',
          _noAction,
          enabled: false,
          disabledReason: 'This thread is waiting on you. Respond to the pending request before snoozing it.',
        )
      else
        RowAction.submenu('Snooze', [
          for (final preset in presets)
            RowAction(
              preset.label,
              () => unawaited(
                state.snoozeThread(
                  address: listed.address,
                  root: listed.root,
                  id: thread.id,
                  until: preset.wake,
                ),
              ),
              detail: preset.when.isEmpty ? null : preset.when,
            ),
          null,
          RowAction('Custom…', () => unawaited(_customSnooze(context))),
        ]),
      null,
      RowAction('Rename thread', _rename),
      RowAction(
        thread.regeneratingTitle ? 'Regenerating…' : 'Regenerate title',
        () => _change(BridgeThreadChange.regenerateTitle),
        enabled: !thread.regeneratingTitle,
        disabledReason: 'T3 is writing a new title for this thread.',
      ),
      if (placement.completedRun && !thread.running)
        RowAction('Mark unread', () => _change(BridgeThreadChange.markUnread)),
      RowAction(
        'Move to project…',
        () => unawaited(moveThreadToProject(context, state, listed)),
        enabled: !thread.running,
        disabledReason: 'Stop the thread before moving it to a project.',
      ),
      RowAction('Continue on another agent host…', () => onMove?.call(listed)),
      null,
      RowAction.submenu('Copy', [
        RowAction('Path', () => _copy(thread.worktree ?? listed.root)),
        if (thread.branch case final branch?)
          RowAction('Branch', () => _copy(branch)),
        RowAction('Thread ID', () => _copy(thread.id)),
      ]),
      if (selected) ...[
        null,
        RowAction('Export record', () => exportSessionRecord(state)),
      ],
      null,
      RowAction(
        thread.archived ? 'Unarchive' : 'Archive thread',
        () => unawaited(
          state.archive(
            thread.id,
            address: listed.address,
            root: listed.root,
            archived: !thread.archived,
          ),
        ),
        enabled: !thread.running,
      ),
      RowAction(
        'Delete…',
        () => unawaited(confirmDeleteSession(context, state, listed)),
        danger: true,
      ),
    ];
  }

  (String, Color) _label(BuildContext context) {
    final ws = context.ws;
    final word = _stateWord(state, listed);
    return switch (word) {
      _StateWord.working => ('Working', ws.accent),
      _StateWord.approval => ('Pending Approval', ws.warning),
      _StateWord.input => ('Awaiting Input', ws.warning),
      _StateWord.settingUp => ('Connecting', ws.textMuted),
      _StateWord.waiting => ('Waiting', ws.textMuted),
      _StateWord.failed => ('Failed', ws.danger),
      _StateWord.done => ('Completed', ws.success),
      _StateWord.none when _snoozed => (
        snoozeWakeLabel(placement.snoozedUntilMs!, now),
        ws.textFaint,
      ),
      _StateWord.none => (_time(), ws.textFaint),
    };
  }

  String _time() {
    final updated = thread.updatedMs;
    return updated == null ? '' : formatAgo(updated, now);
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final (text, color) = _label(context);
    final project = state.isNoProject(listed)
        ? 'No project'
        : projectName(listed.root);
    return RowMenu(
      actions: _actions(context),
      builder: (context, menu, shown) => Tooltip(
        waitDuration: const Duration(milliseconds: 600),
        preferBelow: false,
        decoration: statisticsTipDecoration(context.ws),
        padding: statisticsTipPadding,
        richMessage: _hoverCard(context, project),
        child: Semantics(
          selected: selected,
          child: Shortcuts(
            shortcuts: activateKeys,
            child: InkWell(
              key: Key('session-${thread.id}'),
              onTap: () {
                if (state.session?.id != thread.id ||
                    state.sessionAddress != listed.address) {
                  unawaited(
                    state.open(
                      thread.id,
                      address: listed.address,
                      root: listed.root,
                    ),
                  );
                }
                onShow?.call();
              },
              borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
              child: Ink(
                decoration: BoxDecoration(
                  color: selected ? ws.hover : null,
                  borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
                ),
                child: Padding(
                  padding: const EdgeInsets.fromLTRB(
                    WsMetrics.space3,
                    WsMetrics.space2,
                    WsMetrics.space3,
                    WsMetrics.space2,
                  ),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Row(
                        children: [
                          Expanded(
                            child: Text(
                              project,
                              maxLines: 1,
                              overflow: TextOverflow.ellipsis,
                              style: TextStyle(
                                color: ws.textFaint,
                                fontSize: WsMetrics.fsSmall,
                              ),
                            ),
                          ),
                          Flexible(
                            child: Stack(
                              alignment: Alignment.centerRight,
                              children: [
                                Opacity(
                                  opacity: shown ? 0 : 1,
                                  child: Text(
                                    text,
                                    maxLines: 1,
                                    overflow: TextOverflow.ellipsis,
                                    style: TextStyle(
                                      color: color,
                                      fontSize: WsMetrics.fsSmall,
                                    ),
                                  ),
                                ),
                                menu,
                              ],
                            ),
                          ),
                        ],
                      ),
                      Text(
                        thread.title,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                      ),
                      Row(
                        children: [
                          if (snippet == null) ...[
                            MachineIcon(
                              listed.machine ?? 'server',
                              name: state.hostNameOf(listed.address),
                            ),
                            const SizedBox(width: WsMetrics.space2),
                          ],
                          Expanded(
                            child: Text(
                              snippet ?? state.hostNameOf(listed.address),
                              maxLines: 1,
                              overflow: TextOverflow.ellipsis,
                              style: TextStyle(
                                color: ws.textFaint,
                                fontSize: WsMetrics.fsSmall,
                                height: WsMetrics.lhSmall / WsMetrics.fsSmall,
                              ),
                            ),
                          ),
                        ],
                      ),
                    ],
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }

  TextSpan _hoverCard(BuildContext context, String project) {
    final ws = context.ws;
    final style = statisticsTipStyle(ws).copyWith(height: 1.4);
    final faint = style.copyWith(color: ws.canvas.withValues(alpha: 0.72));
    return TextSpan(
      style: style,
      children: [
        TextSpan(
          text: thread.title,
          style: style.copyWith(fontWeight: WsMetrics.fwSemibold),
        ),
        TextSpan(text: '\n$project', style: faint),
        TextSpan(text: '\n${state.hostNameOf(listed.address)}', style: faint),
        if (thread.branch case final branch?)
          TextSpan(text: '\n$branch', style: faint),
        if (thread.worktree case final worktree?)
          TextSpan(text: '\n$worktree', style: faint),
      ],
    );
  }
}

void _noAction() {}

(String, Color) statusLabel(BuildContext context, RunStatus status) {
  final ws = context.ws;
  return switch (status) {
    RunStatus.idle => ('idle', ws.textFaint),
    RunStatus.running => ('running', ws.accent),
    RunStatus.waitingForYou => ('waiting', ws.warning),
  };
}
