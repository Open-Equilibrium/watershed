import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../agent/agents_section.dart' show AgentIcon;
import '../agent/thread_word.dart';
import '../agent/ticking.dart';
import '../menu.dart';
import '../rust/api/automation.dart';
import '../rust/api/database.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'lookup.dart';
import 'row_agents.dart';
import 'table_cells.dart';
import 'workspace_state.dart';

BridgeWorker? workerOn(BridgeRow row) =>
    row.cells.map((cell) => cell.value.worker).nonNulls.firstOrNull;

bool assignsRows(BridgeAutomationSetup setup) =>
    setup.steps.any((step) => step.kind == BridgeStepKind.assign);

(String, Color) rowWorkLabel(
  BuildContext context,
  RowAgents agents,
  RowWork work,
) {
  final ws = context.ws;
  final session = agents.session;
  return switch (work) {
    RowWork(stage: RowStage.asks) => ('Waits for you', ws.textMuted),
    RowWork(stage: RowStage.starting) => ('Starting', ws.textMuted),
    RowWork(stage: RowStage.waiting) => (
      'Waiting for ${work.hostName}',
      ws.textMuted,
    ),
    RowWork(stage: RowStage.canceling) => ('Canceling', ws.textMuted),
    RowWork(stage: RowStage.refused) => (RowNews.refused.word, ws.danger),
    RowWork(stage: RowStage.queued) => ('Queued', ws.textMuted),
    RowWork(stage: RowStage.stopped) => ('Stopped', ws.textMuted),
    RowWork(stage: RowStage.offline) => ('Offline', ws.textMuted),
    RowWork(stage: RowStage.elsewhere) => ('on ${work.hostName}', ws.textMuted),
    RowWork(stage: RowStage.archived) => ('Archived', ws.textMuted),
    RowWork(stage: RowStage.deleted) => ('Deleted', ws.textMuted),
    RowWork(stage: RowStage.unknown) => ('', ws.textMuted),
    _ when agents.newsOf(work) == RowNews.completed => (
      RowNews.completed.word,
      ws.success,
    ),
    RowWork(:final listed?) => threadWordLabel(
      context,
      session,
      listed,
      session.clock(),
    ),
    _ => ('', ws.textMuted),
  };
}

String _tip(RowWork work) => switch (work) {
  RowWork(stage: RowStage.refused, :final start?) => start.refused!,
  RowWork(stage: RowStage.starting, start: null) =>
    '${work.hostName} has taken it. The agent is about to begin.',
  RowWork(stage: RowStage.starting) =>
    '${work.hostName} has not answered yet. Nothing is written until it does.',
  RowWork(stage: RowStage.waiting) =>
    '${work.hostName} is not connected. The agent starts by itself once it '
        'answers, if the row still meets the conditions.',
  RowWork(stage: RowStage.canceling) =>
    '${work.hostName} may have taken it already. Liquid stops it once it '
        'answers.',
  RowWork(stage: RowStage.queued, :final ahead) =>
    '$ahead ${ahead == 1 ? 'message' : 'messages'} before it',
  RowWork(stage: RowStage.offline) =>
    '${work.hostName} is not connected. The state returns with it.',
  RowWork(stage: RowStage.elsewhere) =>
    'This device is not linked to ${work.hostName}. Link it in Settings › '
        'Agent hosts.',
  RowWork(stage: RowStage.deleted) =>
    'This thread is no longer on ${work.hostName}.',
  RowWork(:final listed?) =>
    'Open the thread “${titled(listed.thread.title)}” on ${work.hostName}',
  _ => 'Open the thread on ${work.hostName}',
};

class AgentCell extends StatelessWidget {
  const AgentCell({
    super.key,
    required this.state,
    required this.table,
    required this.row,
    required this.title,
    required this.worker,
    required this.fields,
    required this.onRemove,
    this.gap = EdgeInsets.zero,
    this.empty = const SizedBox.shrink(),
  });

  final WorkspaceState state;
  final String table;
  final String row;
  final String title;
  final BridgeWorker? worker;
  final List<BridgeField> fields;
  final VoidCallback onRemove;
  final EdgeInsets gap;
  final Widget empty;

  @override
  Widget build(BuildContext context) {
    final agents = state.rowAgents;
    if (agents == null) {
      return switch (worker) {
        null => ListenableBuilder(
          listenable: state.localModel,
          builder: (context, _) => _unassigned(context),
        ),
        final worker => Padding(
          padding: gap,
          child: _face(context, worker.agent, '', context.ws.textMuted),
        ),
      };
    }
    return ListenableBuilder(
      listenable: Listenable.merge([agents, state.localModel]),
      builder: (context, _) {
        final work = agents.follow(table, row, worker, title);
        if (work == null) return _unassigned(context);
        return Padding(
          padding: gap,
          child: work.stage == RowStage.asks
              ? _start(context, work.start!)
              : _button(context, agents, work),
        );
      },
    );
  }

  Widget _unassigned(BuildContext context) {
    final needs = [
      for (final id in state.localModel.needsOf(table, row))
        ?fields.byId(id)?.name,
    ];
    if (needs.isEmpty) return empty;
    return Padding(
      padding: gap,
      child: cellText(
        'Waits for ${needs.join(', ')}',
        style: TextStyle(color: context.ws.textFaint),
      ),
    );
  }

  Widget _start(BuildContext context, BridgeStart start) => Row(
    mainAxisSize: MainAxisSize.min,
    spacing: WsMetrics.space2,
    children: [
      Flexible(
        child: cellText(
          'Waits for you',
          style: TextStyle(color: context.ws.textMuted),
        ),
      ),
      CellButton(
        label: 'Start',
        icon: LucideIcons.play,
        onPressed: () => unawaited(state.localModel.startOutside(start)),
      ),
    ],
  );

  Widget _button(BuildContext context, RowAgents agents, RowWork work) =>
      Ticking(
        active: work.stage == RowStage.working,
        builder: (context) {
          final (label, color) = rowWorkLabel(context, agents, work);
          return Tooltip(
            message: _tip(work),
            child: Semantics(
              button: true,
              label:
                  'Agent: ${work.agent?.name ?? 'thread'}'
                  '${label.isEmpty ? '' : ', $label'}',
              excludeSemantics: true,
              child: CallbackShortcuts(
                bindings: {
                  for (final key in const [
                    SingleActivator(LogicalKeyboardKey.f10, shift: true),
                    SingleActivator(LogicalKeyboardKey.contextMenu),
                  ])
                    key: () => _menu(context, agents, work, _under(context)),
                },
                child: InkWell(
                  borderRadius: BorderRadius.circular(WsMetrics.radius),
                  onTap: () => openRowWork(agents, work, () {
                    _menu(context, agents, work, _under(context));
                  }),
                  onSecondaryTapUp: (details) =>
                      _menu(context, agents, work, details.globalPosition),
                  child: _face(context, work.agent, label, color),
                ),
              ),
            ),
          );
        },
      );

  static Offset _under(BuildContext context) {
    final box = context.findRenderObject()! as RenderBox;
    return box.localToGlobal(box.size.bottomLeft(Offset.zero));
  }

  void _menu(BuildContext context, RowAgents agents, RowWork work, Offset at) =>
      unawaited(() async {
        final chosen = await showContextMenu<VoidCallback>(context, at, (
          choose,
        ) {
          MenuRow entry(String label, VoidCallback run) =>
              MenuRow(label: label, onTap: () => choose(run));
          return [
            if (work.worker case final worker?)
              entry('Open thread', () => unawaited(agents.openWorker(worker))),
            if (work case RowWork(stage: RowStage.refused, :final start?))
              entry('Try again', () => agents.retry(start)),
            if (work case RowWork(
              stage: RowStage.starting || RowStage.waiting,
              :final start?,
            ))
              entry('Cancel start', () => unawaited(agents.cancel(start))),
            if (work case RowWork(stage: RowStage.queued, :final worker?))
              entry('Remove from queue', () => unawaited(agents.stop(worker))),
            if (work
                case RowWork(
                  stage: RowStage.working,
                  :final worker?,
                  :final listed?,
                )
                when listed.thread.running)
              entry('Stop', () => unawaited(agents.stop(worker))),
            if (work case RowWork(
              stage: RowStage.refused || RowStage.canceling,
              :final start?,
            ))
              entry('Dismiss', () => agents.dismiss(start)),
            if (work.worker != null) entry('Remove from row', onRemove),
          ];
        });
        chosen?.call();
      }());

  Widget _face(
    BuildContext context,
    BridgeNamedAgent? agent,
    String label,
    Color color,
  ) {
    final ws = context.ws;
    return SizedBox(
      height: 22,
      child: Row(
        mainAxisSize: MainAxisSize.min,
        spacing: WsMetrics.space2,
        children: [
          agent == null
              ? Icon(LucideIcons.messagesSquare, size: 14, color: ws.textMuted)
              : AgentIcon(title: agent.name),
          Flexible(child: cellText(agent?.name ?? 'Thread')),
          if (label.isNotEmpty)
            Flexible(
              child: cellText(
                label,
                style: TextStyle(
                  color: color,
                  fontFeatures: const [FontFeature.tabularFigures()],
                ),
              ),
            ),
        ],
      ),
    );
  }
}

void openRowWork(RowAgents agents, RowWork work, VoidCallback menu) =>
    switch (work) {
      RowWork(start: _?) => menu(),
      RowWork(:final worker?) => unawaited(agents.openWorker(worker)),
      _ => null,
    };

void openRowAgent(WorkspaceState state, String table, BridgeRow row) {
  final agents = state.rowAgents;
  final work = agents?.of(table, row.id, workerOn(row));
  if (work != null) openRowWork(agents!, work, () {});
}

class RowButton extends StatelessWidget {
  const RowButton({
    super.key,
    required this.state,
    required this.table,
    required this.row,
    required this.field,
    this.gap = EdgeInsets.zero,
  });

  final WorkspaceState state;
  final String table;
  final BridgeRow row;
  final BridgeField field;
  final EdgeInsets gap;

  bool get _assigns => state.automations.value.any(
    (automation) =>
        automation.setup.trigger?.kind == BridgeTriggerKind.clicked &&
        automation.setup.trigger?.field == field.id &&
        assignsRows(automation.setup),
  );

  @override
  Widget build(BuildContext context) {
    final button = Padding(
      padding: gap,
      child: CellButton(
        label: field.name,
        onPressed: () => unawaited(state.press(table, row.id, field.id)),
      ),
    );
    final agents = state.rowAgents;
    if (agents == null) return button;
    return ListenableBuilder(
      listenable: Listenable.merge([agents, state.automations]),
      builder: (context, _) =>
          _assigns && (agents.of(table, row.id, workerOn(row))?.busy ?? false)
          ? const SizedBox.shrink()
          : button,
    );
  }
}
