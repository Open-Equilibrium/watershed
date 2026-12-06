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
import 'session_menus.dart';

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
                          _ThreadGroups(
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

typedef _Project = ({String? address, String root});

({List<_Project> roots, List<HostThread> listed}) _sidebarGroups(
  SessionState state,
) {
  final agentThreads = state.agents.threads;
  final listed = [
    for (final listed in state.recent.value)
      if (!agentThreads.contains(listed.thread.id)) listed,
  ];
  final roots = <_Project>{
    for (final root in state.projects.roots.value) (address: null, root: root),
    for (final thread in listed)
      if (!state.isNoProject(thread))
        (address: thread.address, root: thread.root),
  };
  return (roots: roots.toList(), listed: listed);
}

/// The threads in the order the sidebar lists them: each project's, then those without one.
List<HostThread> sidebarThreads(SessionState state) {
  final groups = _sidebarGroups(state);
  return [
    for (final project in groups.roots)
      for (final thread in groups.listed)
        if (thread.address == project.address &&
            thread.root == project.root &&
            !state.isNoProject(thread))
          thread,
    for (final thread in groups.listed)
      if (state.isNoProject(thread)) thread,
  ];
}

class _ThreadGroups extends StatelessWidget {
  const _ThreadGroups({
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
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([
      state.projects.roots,
      state.recent,
      state.sessionTitle,
      state.status,
      state.model,
      state.agents.list,
      workspace?.open ?? _noPage,
    ]),
    builder: (context, _) {
      final open = workspace?.open.value == null;
      final current = state.session?.id;
      final (:roots, :listed) = _sidebarGroups(state);
      if (state.projects.roots.value.isEmpty && listed.isEmpty) {
        return _NoThreads(state: state);
      }
      Widget session(HostThread listed) => _SessionRow(
        state: state,
        listed: listed,
        selected:
            open &&
            listed.thread.id == current &&
            listed.address == state.sessionAddress,
        word: _stateWord(state, listed),
        onShow: onShow,
        onMove: onMove,
      );
      return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          for (final project in roots) ...[
            _ProjectRow(
              state: state,
              address: project.address,
              root: project.root,
              onShow: onShow,
            ),
            for (final thread in listed)
              if (thread.address == project.address &&
                  thread.root == project.root &&
                  !state.isNoProject(thread))
                session(thread),
          ],
          if (listed.any(state.isNoProject)) ...[
            _ProjectRow(
              state: state,
              address: null,
              root: null,
              onShow: onShow,
            ),
            for (final thread in listed)
              if (state.isNoProject(thread)) session(thread),
          ],
        ],
      );
    },
  );
}

class _NoThreads extends StatelessWidget {
  const _NoThreads({required this.state});

  final SessionState state;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Padding(
          padding: const EdgeInsets.symmetric(
            horizontal: WsMetrics.space3,
            vertical: WsMetrics.space2,
          ),
          child: Text(
            'Add a project folder to start threads in it.',
            style: TextStyle(color: ws.textFaint, fontSize: WsMetrics.fsSmall),
          ),
        ),
        InkWell(
          key: const Key('add-project'),
          borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
          onTap: () => unawaited(_addProject(state)),
          child: Padding(
            padding: const EdgeInsets.symmetric(
              horizontal: WsMetrics.space3,
              vertical: WsMetrics.space2,
            ),
            child: Row(
              children: [
                Icon(LucideIcons.plus, size: 14, color: ws.textMuted),
                const SizedBox(width: WsMetrics.space3),
                Text('Add project…', style: TextStyle(color: ws.textMuted)),
              ],
            ),
          ),
        ),
      ],
    );
  }
}

Future<void> _addProject(SessionState state) async {
  final root = await SourcePlatform.pickFolder();
  if (root != null) await state.addProject(root);
}

class _ProjectRow extends StatelessWidget {
  const _ProjectRow({
    required this.state,
    required this.address,
    required this.root,
    required this.onShow,
  });

  final SessionState state;
  final String? address;
  final String? root;
  final VoidCallback? onShow;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final root = this.root;
    final address = this.address;
    return RowMenu(
      key: Key(['sidebar project', ?address, root ?? 'no project'].join(' ')),
      actions: [
        if (root != null)
          RowAction(
            'Copy path',
            () => unawaited(Clipboard.setData(ClipboardData(text: root))),
          ),
        RowAction('New thread', () {
          state.chooseStartRoot(root, address: address);
          unawaited(state.newSession());
          onShow?.call();
        }),
        RowAction('New thread with Liquid AI', () {
          state.chooseStartRoot(root, address: address);
          unawaited(state.newSession(builtIn: true));
          onShow?.call();
        }),
        if (address == null &&
            root != null &&
            state.projects.canRemove(root)) ...[
          null,
          RowAction(
            'Remove project',
            () => unawaited(state.removeProject(root)),
          ),
        ],
      ],
      builder: (context, menu, _) => Padding(
        padding: const EdgeInsets.symmetric(
          horizontal: WsMetrics.space3,
          vertical: WsMetrics.space2,
        ),
        child: Row(
          children: [
            Expanded(
              child: Text(
                root == null ? 'No project' : projectName(root),
                style: TextStyle(
                  color: ws.textMuted,
                  fontWeight: WsMetrics.fwMedium,
                ),
              ),
            ),
            if (address case final host?) ...[
              MachineIcon(
                state.machineOf(host) ?? 'server',
                name: state.hostNameOf(host),
              ),
              const SizedBox(width: WsMetrics.space2),
            ],
            menu,
          ],
        ),
      ),
    );
  }
}

enum _StateWord {
  none,
  working,
  pendingApproval,
  awaitingInput,
  connecting,
  waiting,
  failed,
  planReady,
  completed,
}

/// The state word of a thread, as T3 Code's sidebar shows it. The open thread's
/// requests and run are live; other threads show what the host reports.
_StateWord _stateWord(SessionState state, HostThread listed) {
  final open =
      listed.thread.id == state.session?.id &&
      listed.address == state.sessionAddress;
  if (open) {
    final request = state.request.value;
    if (request?.approval != null) return _StateWord.pendingApproval;
    if (request != null) return _StateWord.awaitingInput;
    if (state.status.value == RunStatus.running) return _StateWord.working;
  }
  return switch (listed.thread.state) {
    BridgeThreadState.pendingApproval => _StateWord.pendingApproval,
    BridgeThreadState.awaitingInput => _StateWord.awaitingInput,
    BridgeThreadState.working => _StateWord.working,
    BridgeThreadState.connecting => _StateWord.connecting,
    BridgeThreadState.waiting => _StateWord.waiting,
    BridgeThreadState.failed => _StateWord.failed,
    BridgeThreadState.planReady => _StateWord.planReady,
    BridgeThreadState.completed => _StateWord.completed,
    null when listed.thread.running => _StateWord.working,
    null => _StateWord.none,
  };
}

class _SessionRow extends StatelessWidget {
  const _SessionRow({
    required this.state,
    required this.listed,
    required this.selected,
    required this.word,
    required this.onShow,
    this.onMove,
  });

  final SessionState state;
  final HostThread listed;
  final bool selected;
  final _StateWord word;
  final VoidCallback? onShow;
  final void Function(HostThread listed)? onMove;

  BridgeThreadSummary get thread => listed.thread;

  void _rename() {
    final open =
        state.session?.id == thread.id &&
        state.sessionAddress == listed.address;
    if (open) {
      state.renaming.value = true;
      return;
    }
    unawaited(
      state
          .open(thread.id, address: listed.address, root: listed.root)
          .then((_) => state.renaming.value = true),
    );
    onShow?.call();
  }

  void _copy(String text) =>
      unawaited(Clipboard.setData(ClipboardData(text: text)));

  (String, Color) _label(BuildContext context) {
    final ws = context.ws;
    if (thread.archived) return ('archived', ws.textFaint);
    return switch (word) {
      _StateWord.working => ('Working', ws.accent),
      _StateWord.pendingApproval => ('Pending Approval', ws.warning),
      _StateWord.awaitingInput => ('Awaiting Input', ws.warning),
      _StateWord.connecting => ('Connecting', ws.textMuted),
      _StateWord.waiting => ('Waiting', ws.textMuted),
      _StateWord.failed => ('Failed', ws.danger),
      _StateWord.planReady => ('Plan Ready', ws.accent),
      _StateWord.completed => ('Completed', ws.success),
      _StateWord.none => _time(context),
    };
  }

  (String, Color) _time(BuildContext context) {
    final ws = context.ws;
    final updated = thread.updatedMs;
    return (
      updated == null ? '' : formatAgo(updated, DateTime.now()),
      ws.textFaint,
    );
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final (text, color) = _label(context);
    return RowMenu(
      actions: [
        if (selected)
          RowAction('Export record', () => exportSessionRecord(state)),
        RowAction('Rename thread', () => _rename()),
        RowAction(
          'Continue on another agent host…',
          () => onMove?.call(listed),
        ),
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
        null,
        RowAction.submenu('Copy', [
          RowAction('Path', () => _copy(thread.worktree ?? listed.root)),
          if (thread.branch case final branch?)
            RowAction('Branch', () => _copy(branch)),
          RowAction('Thread ID', () => _copy(thread.id)),
        ]),
        null,
        RowAction(
          'Delete…',
          () => unawaited(confirmDeleteSession(context, state, listed)),
          danger: true,
        ),
      ],
      builder: (context, menu, shown) => Semantics(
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
                  WsMetrics.space6,
                  WsMetrics.space2,
                  WsMetrics.space3,
                  WsMetrics.space2,
                ),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Row(
                      children: [
                        Container(
                          width: 7,
                          height: 7,
                          decoration: BoxDecoration(
                            color: color,
                            shape: BoxShape.circle,
                          ),
                        ),
                        const SizedBox(width: WsMetrics.space3),
                        Expanded(
                          child: Text(
                            thread.title,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                          ),
                        ),
                        if (listed.machine case final kind?) ...[
                          MachineIcon(
                            kind,
                            name: state.hostNameOf(listed.address),
                          ),
                          const SizedBox(width: WsMetrics.space2),
                        ],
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
                    if (thread.branch case final branch?)
                      Padding(
                        padding: const EdgeInsets.only(left: 15),
                        child: Text(
                          branch,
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
              ),
            ),
          ),
        ),
      ),
    );
  }
}

(String, Color) statusLabel(BuildContext context, RunStatus status) {
  final ws = context.ws;
  return switch (status) {
    RunStatus.idle => ('idle', ws.textFaint),
    RunStatus.running => ('running', ws.accent),
    RunStatus.waitingForYou => ('waiting', ws.warning),
  };
}
