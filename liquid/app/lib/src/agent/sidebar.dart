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
import '../theme/icons.dart';
import '../theme/machine_icon.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/workspace_switcher.dart';
import '../workspace/workspaces.dart';
import '../workspace/explorer.dart';
import '../workspace/workspace_state.dart';
import 'agents_section.dart';
import 'rail.dart';
import 'side_row.dart';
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
    widget.state.thread.renaming.addListener(_renameRequested);
  }

  @override
  void dispose() {
    widget.state.thread.renaming.removeListener(_renameRequested);
    _field.dispose();
    super.dispose();
  }

  void _renameRequested() {
    if (!widget.state.thread.renaming.value) return;
    widget.state.thread.renaming.value = false;
    _begin();
  }

  void _begin() {
    final title = widget.state.thread.sessionTitle.value ?? '';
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
    if (title.isNotEmpty && title != widget.state.thread.sessionTitle.value) {
      unawaited(widget.state.thread.renameSession(title));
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
      onDoubleTap: widget.state.thread.session == null ? null : _begin,
      child: ValueListenableBuilder(
        valueListenable: widget.state.thread.sessionTitle,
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
    this.section = RailItem.messages,
    this.state,
    this.workspace,
    this.workspaceProblem,
    this.workspaces,
    this.agentProblem,
    this.capabilities,
    this.onPullRequests,
    this.onIssues,
    this.onUsage,
    this.onWorkflows,
    this.onAutomations,
    this.onHistory,
    this.onNewSession,
    this.onNewBuiltInThread,
    this.onShowSession,
    this.onMove,
  });

  final RailItem section;

  final SessionState? state;

  final WorkspaceState? workspace;
  final String? workspaceProblem;

  final Workspaces? workspaces;

  final String? agentProblem;

  final Widget? capabilities;

  final VoidCallback? onPullRequests;
  final VoidCallback? onIssues;
  final VoidCallback? onUsage;
  final VoidCallback? onWorkflows;

  final VoidCallback? onAutomations;

  final VoidCallback? onHistory;

  final VoidCallback? onNewSession;

  final VoidCallback? onNewBuiltInThread;

  final VoidCallback? onShowSession;

  final void Function(HostThread listed)? onMove;

  @override
  Widget build(BuildContext context) => Container(
    width: WsMetrics.widthSide,
    padding: const EdgeInsetsDirectional.fromSTEB(
      WsMetrics.space1,
      WsMetrics.rowHeader,
      WsMetrics.space4,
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
          ),
        Expanded(
          child: IndexedStack(
            index: section.index,
            sizing: StackFit.expand,
            clipBehavior: Clip.none,
            children: [
              _library(context),
              _messages(context),
              capabilities ?? const SizedBox.shrink(),
            ],
          ),
        ),
      ],
    ),
  );

  Widget _list(List<Widget> slivers, List<Widget> foot) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      Expanded(
        child: ClipRect(
          clipper: const SideReach(),
          child: Material(
            type: MaterialType.transparency,
            child: CustomScrollView(clipBehavior: Clip.none, slivers: slivers),
          ),
        ),
      ),
      ...foot,
    ],
  );

  static Widget _warning(String problem, {bool danger = false}) => Padding(
    padding: const EdgeInsets.only(top: WsMetrics.space3),
    child: WarningNotice(problem, danger: danger),
  );

  Widget _library(BuildContext context) {
    final workspace = this.workspace;
    if (workspace == null) return const SizedBox.shrink();
    final ws = context.ws;
    return _list(
      [
        Explorer(state: workspace, underRow: true, sessions: state),
        SliverToBoxAdapter(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              if (workspaceProblem case final problem?) _warning(problem),
              ListenableBuilder(
                listenable: Listenable.merge([
                  workspace.problem,
                  workspace.open,
                ]),
                builder: (context, _) =>
                    switch ((workspace.problem.value, workspace.open.value)) {
                      (final problem?, null) => _warning(problem, danger: true),
                      _ => const SizedBox.shrink(),
                    },
              ),
            ],
          ),
        ),
      ],
      [
        if (onAutomations case final onAutomations?)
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
      ],
    );
  }

  Widget _messages(BuildContext context) {
    final state = this.state;
    if (state == null) return const SizedBox.shrink();
    return _list(
      [
        SliverFillRemaining(
          hasScrollBody: false,
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              if (agentProblem case final problem?) _warning(problem),
              ListenableBuilder(
                listenable: state.hostProblems,
                builder: (context, _) => Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    for (final problem in state.hostProblems.value.values)
                      _warning(problem),
                  ],
                ),
              ),
              AgentsSection(
                state: state,
                onShow: onShowSession,
                onMove: onMove,
                underRow: true,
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
              Expanded(
                child: _ThreadList(
                  state: state,
                  workspace: workspace,
                  onShow: onShowSession,
                  onMove: onMove,
                ),
              ),
            ],
          ),
        ),
      ],
      [
        ValueListenableBuilder(
          valueListenable: state.otherGitHosts,
          builder: (context, _, _) => Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              if (state.otherGitHosts.any) ...[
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
              ],
            ],
          ),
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
      ],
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
            customBorder: sideRowShape,
            child: Container(
              height: WsMetrics.rowSide,
              padding: const EdgeInsets.symmetric(horizontal: sideInset),
              child: Row(
                children: [
                  Icon(icon, size: WsMetrics.iconSm, color: ws.textMuted),
                  const SizedBox(width: sideInset),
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
    trigger: (open) => HeadingButton(tooltip: 'New thread', onPressed: open),
    entries: (choose) => [
      MenuRow(label: 'New thread', onTap: () => choose(false)),
      MenuRow(label: 'New thread with Tide', onTap: () => choose(true)),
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
  final _collapsed = {
    ThreadSection.working,
    ThreadSection.snoozed,
    ThreadSection.settled,
  };
  var _settledShown = _settledInitialCount;
  Timer? _minute;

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
    super.dispose();
  }

  void _toggle(ThreadSection section) => setState(() {
    if (!_collapsed.remove(section)) _collapsed.add(section);
  });

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([
      widget.state.recent,
      widget.state.thread.sessionTitle,
      widget.state.thread.sessionBuiltIn,
      widget.state.thread.status,
      widget.state.thread.request,
      widget.state.agents.list,
      widget.state.snoozePresets,
      widget.workspace?.open ?? _noPage,
    ]),
    builder: (context, _) {
      final visible = _visibleThreads(widget.state);
      return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          if (visible.isEmpty) const _NoThreads() else ..._sections(visible),
        ],
      );
    },
  );

  List<Widget> _sections(List<HostThread> visible) {
    final state = widget.state;
    final now = state.clock();
    final list = partitionThreads(visible, now);
    final open = widget.workspace?.open.value == null;
    bool isOpen(HostThread listed) => state.isOpenThread(listed);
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
      if (list.working.isEmpty && list.snoozed.isEmpty) const Spacer(),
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

  Widget _card(HostThread listed, {DateTime? now, bool open = true}) =>
      _ThreadCard(
        state: widget.state,
        listed: listed,
        now: now ?? widget.state.clock(),
        selected: open && widget.state.isOpenThread(listed),
        onShow: widget.onShow,
        onMove: widget.onMove,
      );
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
        customBorder: sideRowShape,
        child: Container(
          height: WsMetrics.rowSide,
          padding: const EdgeInsets.symmetric(horizontal: sideInset),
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
                  fontWeight: WsMetrics.fwSemibold,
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
      customBorder: sideRowShape,
      child: Container(
        height: WsMetrics.rowSide,
        padding: const EdgeInsets.symmetric(horizontal: sideInset),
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
  final open = state.isOpenThread(listed);
  if (open) {
    final request = state.thread.request.value;
    if (request?.approval != null) return _StateWord.approval;
    if (request != null) return _StateWord.input;
    if (state.thread.status.value == RunStatus.running) {
      return _StateWord.working;
    }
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

class _Ticking extends StatefulWidget {
  const _Ticking({required this.active, required this.builder});

  final bool active;
  final WidgetBuilder builder;

  @override
  State<_Ticking> createState() => _TickingState();
}

class _TickingState extends State<_Ticking> {
  Timer? _second;

  @override
  void initState() {
    super.initState();
    _sync();
  }

  @override
  void didUpdateWidget(_Ticking old) {
    super.didUpdateWidget(old);
    _sync();
  }

  @override
  void dispose() {
    _second?.cancel();
    super.dispose();
  }

  void _sync() {
    if (!widget.active) {
      _second?.cancel();
      _second = null;
    } else {
      _second ??= Timer.periodic(const Duration(seconds: 1), (_) {
        if (mounted) setState(() {});
      });
    }
  }

  @override
  Widget build(BuildContext context) => widget.builder(context);
}

class _ThreadCard extends StatelessWidget {
  const _ThreadCard({
    required this.state,
    required this.listed,
    required this.now,
    required this.selected,
    required this.onShow,
    this.onMove,
  });

  final SessionState state;
  final HostThread listed;
  final DateTime now;
  final bool selected;
  final VoidCallback? onShow;
  final void Function(HostThread listed)? onMove;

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
    if (state.isOpenThread(listed)) {
      state.thread.renaming.value = true;
      return;
    }
    unawaited(
      state.openThread(
        thread.id,
        address: listed.address,
        root: listed.root,
        renameOnAttach: true,
      ),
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
      _StateWord.working => (_working(), ws.accent),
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

  String _working() {
    final since = thread.placement.workingSinceMs;
    return since == null
        ? 'Working'
        : 'Working ${formatWorkingDuration(state.clock().millisecondsSinceEpoch - since)}';
  }

  String _time() {
    final updated = thread.updatedMs;
    return updated == null ? '' : formatAgo(updated, now);
  }

  static Widget _soft(bool tide, Widget child) =>
      tide ? SoftStart(child: child) : child;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final tide = selected && state.thread.sessionBuiltIn.value;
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
                if (!state.isOpenThread(listed)) {
                  unawaited(
                    state.openThread(
                      thread.id,
                      address: listed.address,
                      root: listed.root,
                    ),
                  );
                }
                onShow?.call();
              },
              customBorder: sideRowShape,
              child: Ink(
                decoration: ShapeDecoration(
                  color: selected && !tide ? ws.hover : null,
                  shape: sideRowShape,
                ),
                child: _soft(
                  tide,
                  Padding(
                    padding: EdgeInsetsDirectional.fromSTEB(
                      sideInset,
                      WsMetrics.space2,
                      tide ? SoftStart.endPadding : sideInset,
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
                                    child: _Ticking(
                                      active:
                                          _stateWord(state, listed) ==
                                          _StateWord.working,
                                      builder: (context) {
                                        final (text, color) = _label(context);
                                        return Text(
                                          text,
                                          maxLines: 1,
                                          overflow: TextOverflow.ellipsis,
                                          style: TextStyle(
                                            color: color,
                                            fontSize: WsMetrics.fsSmall,
                                          ),
                                        );
                                      },
                                    ),
                                  ),
                                  menu,
                                ],
                              ),
                            ),
                          ],
                        ),
                        Row(
                          spacing: WsMetrics.space2,
                          children: [
                            Expanded(
                              child: Text(
                                thread.title,
                                maxLines: 1,
                                overflow: TextOverflow.ellipsis,
                                style: tide
                                    ? const TextStyle(
                                        fontWeight: WsMetrics.fwSemibold,
                                      )
                                    : null,
                              ),
                            ),
                            ?_pullRequestBadge(context),
                          ],
                        ),
                        Row(
                          spacing: WsMetrics.space2,
                          children: [
                            MachineIcon(
                              listed.machine ?? 'server',
                              name: state.hostNameOf(listed.address),
                            ),
                            Flexible(
                              child: Text(
                                state.hostNameOf(listed.address),
                                maxLines: 1,
                                overflow: TextOverflow.ellipsis,
                                style: _small(ws),
                              ),
                            ),
                            if (thread.branch case final branch?) ...[
                              Text('·', style: _small(ws)),
                              Flexible(
                                child: Text(
                                  branch,
                                  maxLines: 1,
                                  overflow: TextOverflow.ellipsis,
                                  style: _small(ws),
                                ),
                              ),
                            ],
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
      ),
    );
  }

  static TextStyle _small(WsPalette ws) => TextStyle(
    color: ws.textFaint,
    fontSize: WsMetrics.fsSmall,
    height: WsMetrics.lhSmall / WsMetrics.fsSmall,
  );

  Widget? _pullRequestBadge(BuildContext context) {
    final ws = context.ws;
    final (icon, color, kind) = switch (thread.pullRequest?.state) {
      BridgePullRequestState.open => (
        LucideIcons.gitPullRequest,
        ws.success,
        'Open',
      ),
      BridgePullRequestState.draft => (
        LucideIcons.gitPullRequestDraft,
        ws.textFaint,
        'Draft',
      ),
      _ => (null, null, null),
    };
    if (icon == null || color == null) return null;
    final number = thread.pullRequest!.number;
    return Semantics(
      label: '$kind pull request #$number',
      excludeSemantics: true,
      child: Row(
        mainAxisSize: MainAxisSize.min,
        spacing: WsMetrics.space1,
        children: [
          Icon(icon, size: WsMetrics.iconSm, color: color),
          Text(
            '$number',
            style: TextStyle(color: color, fontSize: WsMetrics.fsSmall),
          ),
        ],
      ),
    );
  }

  TextSpan _hoverCard(BuildContext context, String project) {
    final ws = context.ws;
    final style = statisticsTipStyle(ws).copyWith(height: 1.4);
    final faint = style.copyWith(color: ws.card.withValues(alpha: 0.72));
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
        if (thread.pullRequest case final pr?)
          TextSpan(text: '\n${_pullRequestLine(pr)}', style: faint),
      ],
    );
  }
}

void _noAction() {}

String _pullRequestLine(BridgeThreadPullRequest pr) => [
  'Pull request #${pr.number}',
  switch (pr.state) {
    BridgePullRequestState.open => 'Open',
    BridgePullRequestState.draft => 'Draft',
    BridgePullRequestState.merged => 'Merged',
    BridgePullRequestState.closed => 'Closed',
  },
  ?switch (pr.checks) {
    BridgeChecksState.passing => 'Checks passing',
    BridgeChecksState.failing => 'Checks failing',
    BridgeChecksState.running => 'Checks running',
    BridgeChecksState.none => null,
  },
].join(' · ');

(String, Color) statusLabel(BuildContext context, RunStatus status) {
  final ws = context.ws;
  return switch (status) {
    RunStatus.idle => ('idle', ws.textFaint),
    RunStatus.running => ('running', ws.accent),
    RunStatus.waitingForYou => ('waiting', ws.warning),
  };
}
