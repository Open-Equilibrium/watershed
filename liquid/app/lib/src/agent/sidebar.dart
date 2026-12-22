import 'package:flutter/material.dart';

import '../controls.dart';
import '../menu.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/workspace_switcher.dart';
import '../workspace/workspaces.dart';
import '../workspace/explorer.dart';
import '../workspace/workspace_state.dart';
import 'agents_section.dart';
import 'folder_drop.dart';
import 'host_pressure.dart';
import 'provider_update_pill.dart';
import 'rail.dart';
import 'side_pages.dart';
import 'threads_panel.dart';
import 'side_row.dart';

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
    required this.onPage,
    required this.onAutomations,
    required this.onNewSession,
    required this.onNewBuiltInThread,
    required this.onShowSession,
    required this.onProviders,
    this.onMove,
    this.onProjectSettings,
  });

  final RailItem section;

  final SessionState? state;

  final WorkspaceState? workspace;
  final String? workspaceProblem;

  final Workspaces? workspaces;

  final String? agentProblem;

  final Widget? capabilities;

  final ValueChanged<AgentPage> onPage;
  final VoidCallback onAutomations;
  final VoidCallback onNewSession;
  final VoidCallback onNewBuiltInThread;
  final VoidCallback onShowSession;
  final ValueChanged<String?> onProviders;

  final void Function(HostThread listed)? onMove;

  final void Function(ProjectPlace project)? onProjectSettings;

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
        ValueListenableBuilder(
          valueListenable: workspace.automations,
          builder: (context, automations, _) {
            final attention = automations
                .where((automation) => automation.attention != null)
                .length;
            return _FootRow(
              LucideIcons.zap,
              'Automations',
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
                        Text('$attention', style: smallStyle(ws.warning)),
                      ],
                    ),
            );
          },
        ),
        _FootRow(
          LucideIcons.clock,
          'History',
          onTap: () =>
              workspace.history.value = (block: null, name: '', page: null),
        ),
      ],
    );
  }

  Widget _messages(BuildContext context) {
    final state = this.state;
    if (state == null) return const SizedBox.shrink();
    Widget page(IconData icon, String label, AgentPage page) =>
        _FootRow(icon, label, onTap: () => onPage(page));
    final list = _list(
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
              Expanded(
                child: ThreadsPanel(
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
                page(
                  LucideIcons.gitPullRequest,
                  'Pull requests',
                  AgentPage.pullRequests,
                ),
                page(LucideIcons.circleDot, 'Issues', AgentPage.issues),
              ],
            ],
          ),
        ),
        page(LucideIcons.barChart3, 'Usage', AgentPage.usage),
        page(LucideIcons.gitBranch, 'Workflows', AgentPage.workflows),
        HostPressureRow(state: state, onShow: onShowSession, onMove: onMove),
        ProviderUpdatePill(state: state, onProviders: onProviders),
      ],
    );
    return FolderDrop(state: state, onShow: onShowSession, child: list);
  }
}

class _FootRow extends StatelessWidget {
  _FootRow(this.icon, this.label, {required this.onTap, this.trailing})
    : super(key: Key('sidebar ${label.toLowerCase()}'));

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
        child: SideLine(
          onTap: onTap,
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
