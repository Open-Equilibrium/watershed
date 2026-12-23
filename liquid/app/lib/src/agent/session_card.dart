import 'dart:async';

import 'package:flutter/material.dart';

import '../menu.dart';
import '../session/turn_scope.dart';
import '../rust/api/details.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/workspace_state.dart';
import 'routine_dialog.dart';
import 'branch_menu.dart';
import 'card_agent.dart';
import 'card_editor.dart';
import 'card_machine_load.dart';
import 'card_reorder.dart';
import 'changes_row.dart';
import 'card_automations.dart';
import 'card_environment.dart';
import 'card_limits.dart';
import 'card_lineage.dart';
import 'card_repositories.dart';
import 'card_scripts.dart';
import 'card_servers.dart';
import 'card_usage.dart';
import 'git_actions.dart';
import 'instruction_list.dart';
import 'pull_request_rows.dart';
import 'row_message.dart';
import 'session_card_layout.dart';
import 'session_card_rows.dart';
import 'session_card_settings.dart';
import 'session_card_statistics.dart';

class SessionCard extends StatefulWidget {
  const SessionCard({
    super.key,
    required this.state,
    required this.settings,
    required this.onChanges,
    required this.onRunScript,
    required this.onPullRequest,
    required this.beside,
    required this.onOutsidePress,
    this.workspace,
    this.sourceOpener,
  });

  final SessionState state;
  final SessionCardSettingsController settings;
  final WorkspaceState? workspace;
  final SourceOpener? sourceOpener;

  final ValueChanged<DiffScope> onChanges;

  final ValueChanged<BridgeProjectScript> onRunScript;

  final VoidCallback onPullRequest;

  final bool beside;

  final VoidCallback onOutsidePress;

  @override
  State<SessionCard> createState() => _SessionCardState();
}

class _SessionCardState extends State<SessionCard> {
  final _contentKey = GlobalKey(debugLabel: 'session card content');

  Map<CardDensity, double> _heights = const {};
  String? _measuredFor;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final route = ModalRoute.of(context);
    void leave() {
      final coveredByRoute = route != null && !route.isCurrent;
      if (!widget.beside && !coveredByRoute) {
        widget.onOutsidePress();
      }
    }

    return Focus(
      canRequestFocus: false,
      skipTraversal: true,
      onFocusChange: (hasFocus) {
        if (!hasFocus) leave();
      },
      child: TapRegion(
        groupId: cardTapGroup,
        onTapOutside: (_) => leave(),
        child: DecoratedBox(
          key: const Key('session-card-frame'),
          decoration: BoxDecoration(
            borderRadius: BorderRadius.circular(WsMetrics.radius),
            boxShadow: ws.shadow,
          ),
          child: Material(
            color: ws.surface,
            borderRadius: BorderRadius.circular(WsMetrics.radius),
            clipBehavior: Clip.antiAlias,
            child: LayoutBuilder(
              builder: (context, box) => GitStatusBuilder(
                state: widget.state,
                builder: (git) => ListenableBuilder(
                  listenable: Listenable.merge([
                    widget.settings,
                    widget.state.recent,
                    widget.state.thread.turns,
                    widget.state.thread.statistics,
                    widget.state.thread.status,
                    widget.state.thread.contextWindow,
                    widget.state.thread.servers,
                    widget.state.thread.repositories,
                    widget.state.thread.projectScripts,
                    widget.state.thread.automations,
                    widget.state.agents.open,
                    widget.state.thread.tools,
                    widget.state.thread.model,
                    widget.state.thread.lineage,
                    widget.state.thread.limits,
                    widget.state.thread.sourceLimits,
                    widget.state.thread.hostName,
                    git.running,
                  ]),
                  builder: (context, _) => _content(context, box.maxHeight),
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }

  Widget _content(BuildContext context, double maxHeight) {
    final state = widget.state;
    final shown = widget.settings.value;
    final git = state.thread.git.value;
    final problem = git.problem.value;
    final repository = git.gitThread;
    final listed = state.thread.listed;
    final host = state.thread.hostName.value;
    final hasWorkspace =
        shown.shows(CardItem.workspace) &&
        state.thread.session != null &&
        host != null &&
        host.isNotEmpty;
    final hasBranch =
        shown.shows(CardItem.branch) &&
        (repository || (problem != null && listed?.thread.branch != null));
    final hasPull = shown.shows(CardItem.branch) && repository;
    final hasGit =
        shown.shows(CardItem.gitActions) &&
        (repository || git.running.value != null);
    final hasChanges = shown.shows(CardItem.changes) && repository;
    final servers = shown.shows(CardItem.servers)
        ? state.thread.servers.value
        : const <BridgeLocalServer>[];
    final repositories = shown.shows(CardItem.gitActions) && repository
        ? state.thread.repositories.value
        : const <BridgeRepository>[];
    final scripts = shown.shows(CardItem.scripts)
        ? state.thread.projectScripts.value
        : const <BridgeProjectScript>[];
    final showAutomations = shown.shows(CardItem.automations);
    final automations = showAutomations
        ? state.thread.automations.value
        : const <BridgeAutomation>[];
    final agent = state.agents.composing.value ? null : state.agents.open.value;
    final instructions = state.thread.tools.instructions.isNotEmpty;
    final lineage = state.thread.lineage.value;
    final hasLineage =
        shown.shows(CardItem.lineage) &&
        lineage != null &&
        showsLineage(lineage);
    final hasSideChats =
        shown.shows(CardItem.sideChats) &&
        lineage != null &&
        showsSideChats(lineage);
    final hasStatistics = shown.shows(CardItem.statistics);
    final hasOpenIn =
        shown.shows(CardItem.openIn) && state.thread.session != null;
    final hasMachineLoad =
        shown.shows(CardItem.machineLoad) && state.thread.session != null;
    final limits = shown.shows(CardItem.usage)
        ? state.thread.limits.value
        : null;
    final model = state.thread.model.value;
    final limitRows = shown.shows(CardItem.usage)
        ? cardLimits(
            limits,
            state.thread.sourceLimits.value ?? const [],
            instance: model?.instance,
            model: model?.model,
            now: state.clock().millisecondsSinceEpoch,
          )
        : const <CardLimit>[];
    final hasUsage = limitRows.isNotEmpty || limits?.notice != null;
    final window = shown.shows(CardItem.context)
        ? state.thread.contextWindow.value
        : null;
    final signature = [
      hasWorkspace,
      hasBranch,
      hasPull,
      hasGit,
      hasChanges,
      repositories.length,
      scripts.length,
      servers.length,
      showAutomations,
      automations.length,
      agent != null,
      state.thread.tools.instructions.length,
      hasLineage,
      hasSideChats,
      hasStatistics,
      hasUsage,
      hasOpenIn,
      hasMachineLoad,
      window != null,
    ].join(' ');
    final measured = _measuredFor == signature
        ? _heights
        : const <CardDensity, double>{};
    final density = resolveCardDensity(
      maxHeight,
      full: measured[CardDensity.full] ?? 0,
      compact: measured[CardDensity.compact] ?? 0,
    );
    _measure(density, signature);
    final full = density == CardDensity.full;
    final showGit = hasGit && (full || git.running.value != null);
    final anyRow =
        hasWorkspace ||
        hasOpenIn ||
        hasBranch ||
        hasPull ||
        hasGit ||
        hasChanges ||
        repositories.isNotEmpty ||
        scripts.isNotEmpty ||
        servers.isNotEmpty ||
        automations.isNotEmpty ||
        agent != null ||
        instructions ||
        hasLineage ||
        hasSideChats ||
        hasStatistics ||
        hasUsage ||
        hasMachineLoad ||
        window != null;

    final builders = <String, Widget Function(bool divided)>{
      if (full && host != null && hasWorkspace)
        'workspace': (divided) => CardSection(
          divided: divided,
          children: [EnvironmentRow(state: state, host: host)],
        ),
      if (full && hasOpenIn)
        'openIn': (divided) => CardSection(
          divided: divided,
          children: [
            OpenInEditorRow(
              key: ObjectKey(state.thread.session),
              state: state,
              settings: widget.settings,
            ),
          ],
        ),
      if (full && scripts.isNotEmpty)
        'scripts': (divided) => ProjectScriptsSection(
          scripts: scripts,
          divided: divided,
          onRun: widget.onRunScript,
        ),
      if (hasBranch)
        'branch': (divided) => CardSection(
          divided: divided,
          children: [
            BranchRow(state: state),
            if (hasPull)
              PullRequestRows(state: state, onOpen: widget.onPullRequest),
          ],
        ),
      if (showGit)
        'gitActions': (divided) => CardSection(
          divided: divided,
          children: [GitActionsControl(state: state)],
        ),
      if (full && repositories.isNotEmpty)
        'repositories': (divided) =>
            RepositoriesSection(repositories: repositories, divided: divided),
      if (hasChanges)
        'changes': (divided) => CardSection(
          divided: divided,
          children: [ChangesRow(state: state, onOpen: widget.onChanges)],
        ),
      if (full && servers.isNotEmpty)
        'servers': (divided) =>
            ServersSection(state: state, servers: servers, divided: divided),
      if (agent != null)
        'agent': (divided) => AgentSection(
          state: state,
          workspace: widget.workspace,
          sourceOpener: widget.sourceOpener,
          hosted: agent,
          divided: divided,
        )
      else if (full && instructions)
        'agent': (divided) => InstructionList(
          thread: state.thread,
          divided: divided,
          openerOf: widget.sourceOpener,
        ),
      if (full && showAutomations && (automations.isNotEmpty || agent != null))
        'automations': (divided) => AutomationsSection(
          state: state,
          tasks: automations,
          divided: divided,
          onAdd: agent == null || state.agents.earlier
              ? null
              : () => unawaited(showAddRoutine(context, state.agents, agent)),
        ),
      if (full && lineage != null && hasLineage)
        'lineage': (divided) =>
            LineageSection(state: state, lineage: lineage, divided: divided),
      if (full && lineage != null && hasSideChats)
        'sideChats': (divided) =>
            SideChatsSection(state: state, lineage: lineage, divided: divided),
      if (hasStatistics)
        'figures': (divided) =>
            _StatisticsSection(state: state, divided: divided),
      if (hasUsage)
        'usage': (divided) => UsageSection(
          state: state,
          limits: limits,
          rows: limitRows,
          divided: divided,
        ),
      if (window != null)
        'context': (divided) => CardSection(
          divided: divided,
          children: [ContextRow(window: window)],
        ),
      if (full && hasMachineLoad)
        'machineLoad': (divided) =>
            MachineLoadSection(state: state, divided: divided),
    };
    final visible = [
      for (final id in resolveCardOrder(widget.settings.value.order))
        if (builders.containsKey(id)) id,
    ];
    final blocks = <Widget>[
      for (final (index, id) in visible.indexed)
        ReorderableBlock(
          key: ValueKey(id),
          id: id,
          onDrop: _drop,
          onStep: _step,
          child: builders[id]!(index > 0),
        ),
      if (!anyRow)
        CardSection(
          children: [
            MenuButton<bool>(
              listenable: widget.settings,
              entries: (choose) =>
                  threadDetailsEntries(widget.settings, choose),
              trigger: (open) => _ChooseRow(onOpen: open),
            ),
          ],
        ),
    ];

    return GestureDetector(
      onSecondaryTapUp: (details) =>
          unawaited(_openMenu(details.globalPosition)),
      child: _ScrollFade(
        child: ListView(
          shrinkWrap: true,
          padding: EdgeInsets.zero,
          children: [
            Column(
              key: _contentKey,
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                if (widget.workspace case final workspace?)
                  RowSection(workspace: workspace, state: state),
                ...blocks,
              ],
            ),
          ],
        ),
      ),
    );
  }

  void _measure(CardDensity density, String signature) {
    if (density == CardDensity.essential) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      final height = _contentKey.currentContext?.size?.height;
      if (!mounted || height == null) return;
      final current = _measuredFor == signature
          ? _heights
          : const <CardDensity, double>{};
      if (_measuredFor == signature && current[density] == height) return;
      setState(() {
        _measuredFor = signature;
        _heights = {...current, density: height};
      });
    });
  }

  void _drop(String dragged, String target) {
    if (dragged == target) return;
    final order = resolveCardOrder(widget.settings.value.order);
    order.remove(dragged);
    order.insert(order.indexOf(target), dragged);
    _saveOrder(order);
  }

  void _step(String id, int step) {
    final order = resolveCardOrder(widget.settings.value.order);
    final from = order.indexOf(id);
    final to = from + step;
    if (to < 0 || to >= order.length) return;
    order
      ..removeAt(from)
      ..insert(to, id);
    _saveOrder(order);
  }

  void _saveOrder(List<String> order) =>
      unawaited(widget.settings.change(widget.settings.value.withOrder(order)));

  Future<void> _openMenu(Offset at) => showContextMenu<bool>(
    context,
    at,
    (choose) => threadDetailsEntries(widget.settings, choose),
    listenable: widget.settings,
  );
}

class _ChooseRow extends StatelessWidget {
  const _ChooseRow({required this.onOpen});

  final VoidCallback? onOpen;

  @override
  Widget build(BuildContext context) => CardRow(
    key: const Key('choose-rows'),
    onTap: onOpen,
    children: [
      Icon(
        LucideIcons.slidersHorizontal,
        size: 16,
        color: context.ws.textFaint,
      ),
      const Flexible(
        child: Text('Choose what to show', overflow: TextOverflow.ellipsis),
      ),
    ],
  );
}

class _ScrollFade extends StatefulWidget {
  const _ScrollFade({required this.child});

  final Widget child;

  @override
  State<_ScrollFade> createState() => _ScrollFadeState();
}

class _ScrollFadeState extends State<_ScrollFade> {
  static const _depth = 24.0;

  bool _above = false;
  bool _below = false;

  @override
  Widget build(BuildContext context) {
    final child = NotificationListener<Notification>(
      onNotification: (notification) {
        final metrics = switch (notification) {
          ScrollMetricsNotification(:final metrics) => metrics,
          ScrollNotification(:final metrics) => metrics,
          _ => null,
        };
        if (metrics != null) {
          final above = metrics.extentBefore > 0;
          final below = metrics.extentAfter > 0;
          if (above != _above || below != _below) {
            setState(() {
              _above = above;
              _below = below;
            });
          }
        }
        return false;
      },
      child: widget.child,
    );
    if (!_above && !_below) return child;
    return ShaderMask(
      blendMode: BlendMode.dstIn,
      shaderCallback: (bounds) {
        final depth = (_depth / bounds.height).clamp(0.0, 0.5);
        return LinearGradient(
          begin: Alignment.topCenter,
          end: Alignment.bottomCenter,
          colors: [
            _above ? Colors.transparent : Colors.black,
            Colors.black,
            Colors.black,
            _below ? Colors.transparent : Colors.black,
          ],
          stops: [0, depth, 1 - depth, 1],
        ).createShader(bounds);
      },
      child: child,
    );
  }
}

class _StatisticsSection extends StatelessWidget {
  const _StatisticsSection({required this.state, required this.divided});

  final SessionState state;
  final bool divided;

  @override
  Widget build(BuildContext context) => CardSection(
    divided: divided,
    children: [
      CardRow(
        onTap: () => state.statisticsOpen.value = true,
        children: [
          Icon(LucideIcons.barChart3, size: 16, color: context.ws.textFaint),
          const Text('Statistics'),
        ],
      ),
    ],
  );
}
