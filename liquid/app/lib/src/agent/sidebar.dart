import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart';
import '../menu.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../while_shown.dart';
import '../workspace/workspace_switcher.dart';
import '../workspace/workspaces.dart';
import '../workspace/explorer.dart';
import '../workspace/workspace_state.dart';
import 'agents_section.dart';
import 'automation_entry.dart';
import 'folder_drop.dart';
import 'host_pressure.dart';
import 'provider_update_pill.dart';
import 'rail.dart';
import 'side_pages.dart';
import 'threads_panel.dart';
import 'side_row.dart';

class const Sidebar({
  super.key,
  final RailItem section = .messages,
  final bool underTopRow = true,
  final SessionState? state,
  final WorkspaceState? workspace,
  final String? workspaceProblem,
  final Workspaces? workspaces,
  final VoidCallback? onUnopened,
  final VoidCallback? onMoveWorkspace,
  final String? agentProblem,
  final Widget? capabilities,
  required final ValueChanged<AgentPage> onPage,
  required final VoidCallback onAutomations,
  required final VoidCallback onNewSession,
  required final VoidCallback onNewBuiltInThread,
  required final VoidCallback onShowSession,
  required final void Function({required bool results}) onUpdates,
  final void Function(HostThread listed)? onMove,
  final void Function(ProjectPlace project)? onProjectSettings,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Container(
    width: WsMetrics.widthSide,
    padding: .fromSTEB(
      WsMetrics.space1,
      underTopRow ? WsMetrics.rowHeader : WsMetrics.space3,
      WsMetrics.space4,
      WsMetrics.space4,
    ),
    child: Column(
      crossAxisAlignment: .stretch,
      children: [
        if (workspace != null || workspaces != null)
          WorkspaceSwitcher(
            key: ValueKey((workspace, workspaces)),
            state: workspace,
            workspaces: workspaces,
            onUnopened: onUnopened,
            onMoveWorkspace: onMoveWorkspace,
          ),
        Expanded(
          child: IndexedStack(
            index: section.index,
            sizing: .expand,
            clipBehavior: .none,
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
    crossAxisAlignment: .stretch,
    children: [
      Expanded(
        child: ClipRect(
          clipper: const SideReach(),
          child: Material(
            type: .transparency,
            child: CustomScrollView(clipBehavior: .none, slivers: slivers),
          ),
        ),
      ),
      ...foot,
    ],
  );

  static Widget _warning(String problem, {bool danger = false}) => Padding(
    padding: const .only(top: WsMetrics.space3),
    child: WarningNotice(problem, danger: danger),
  );

  Widget _library(BuildContext context) {
    final workspace = this.workspace;
    if (workspace == null) return const SizedBox.shrink();
    return _list(
      [
        Explorer(state: workspace, underRow: true, sessions: state),
        SliverToBoxAdapter(
          child: Column(
            crossAxisAlignment: .stretch,
            children: [
              if (workspaceProblem case final problem?) _warning(problem),
              WhileShown(
                listenable: .merge([workspace.problem, workspace.open]),
                builder: (context) =>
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
        _automations('sidebar automations'),
        _FootRow(
          key: const Key('sidebar history'),
          LucideIcons.clock,
          'History',
          onTap: () => workspace.showHistory(null),
        ),
      ],
    );
  }

  Widget _automations(String key) => WhileShown(
    listenable: .merge([
      workspace?.automations,
      workspace?.starts,
      state?.scheduledTasks,
    ]),
    builder: (context) {
      final ws = context.ws;
      final needing = automationEntries(
        workspace,
        state,
      ).where((entry) => entry.needsYou).length;
      return _FootRow(
        key: Key(key),
        LucideIcons.zap,
        'Automations',
        onTap: onAutomations,
        trailing: needing == 0
            ? null
            : Semantics(
                label:
                    '${plural(needing, 'Automation')} '
                    '${needing == 1 ? 'needs' : 'need'} you',
                excludeSemantics: true,
                child: Row(
                  mainAxisSize: .min,
                  spacing: WsMetrics.space1,
                  children: [
                    Icon(
                      LucideIcons.triangleAlert,
                      size: 12,
                      color: ws.warning,
                    ),
                    Text('$needing', style: smallStyle(ws.warning)),
                  ],
                ),
              ),
      );
    },
  );

  Widget _messages(BuildContext context) {
    final state = this.state;
    if (state == null) return const SizedBox.shrink();
    Widget page(IconData icon, String label, AgentPage page) => _FootRow(
      key: Key('sidebar ${label.toLowerCase()}'),
      icon,
      label,
      onTap: () => onPage(page),
    );
    final list = _list(
      [
        SliverToBoxAdapter(
          child: Column(
            crossAxisAlignment: .stretch,
            children: [
              if (agentProblem case final problem?) _warning(problem),
              WhileShown(
                listenable: state.hostProblems,
                builder: (context) => Column(
                  crossAxisAlignment: .stretch,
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
            ],
          ),
        ),
        ThreadsPanel(
          state: state,
          workspace: workspace,
          onShow: onShowSession,
          onMove: onMove,
          onProjectSettings: onProjectSettings,
          newThread: _NewThreadButton(
            onNew: onNewSession,
            onBuiltIn: onNewBuiltInThread,
          ),
        ),
      ],
      [
        WhileShown(
          listenable: state.gitHosts,
          builder: (context) => Column(
            crossAxisAlignment: .stretch,
            children: [
              if (state.gitHosts.any) ...[
                page(
                  LucideIcons.gitPullRequest,
                  'Pull requests',
                  .pullRequests,
                ),
                page(LucideIcons.circleDot, 'Issues', .issues),
              ],
            ],
          ),
        ),
        _automations('messages automations'),
        page(LucideIcons.barChart3, 'Usage', .usage),
        page(LucideIcons.gitBranch, 'Workflows', .workflows),
        if (section == .messages) ...[
          HostPressureRow(state: state, onShow: onShowSession, onMove: onMove),
          ProviderUpdatePill(state: state, onUpdates: onUpdates),
        ],
      ],
    );
    return FolderDrop(state: state, onShow: onShowSession, child: list);
  }
}

class const _FootRow(
  final IconData icon,
  final String label, {
  super.key,
  required final VoidCallback onTap,
  final Widget? trailing,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Material(
      type: .transparency,
      child: Tooltip(
        message: label,
        child: SideLine(
          onTap: onTap,
          children: [
            SmallIcon(icon, ws.textMuted),
            const SizedBox(width: sideInset),
            Expanded(
              child: Text(label, style: TextStyle(color: ws.textMuted)),
            ),
            ?trailing,
          ],
        ),
      ),
    );
  }
}

class const _NewThreadButton({
  required final VoidCallback onNew,
  required final VoidCallback onBuiltIn,
}) extends StatelessWidget {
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
