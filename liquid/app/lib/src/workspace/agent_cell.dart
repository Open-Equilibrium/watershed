import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../agent/agents_section.dart' show AgentIcon, agentFace;
import '../agent/thread_word.dart';
import '../agent/ticking.dart';
import '../format.dart' show forAll;
import '../menu.dart';
import '../owns.dart';
import '../rust/third_party/liquid_core.dart';
import '../rust/api/automation.dart';
import '../rust/api/database.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'assign_dialogs.dart';
import 'lookup.dart';
import 'row_agents.dart';
import 'table_cells.dart';
import 'workspace_state.dart';

BridgeWorker? workerOn(BridgeRow row) =>
    row.cells.map((cell) => cell.value.worker).nonNulls.firstOrNull;

bool assignsRows(BridgeAutomationSetup setup) =>
    setup.steps.any((step) => step.kind == .assign);

(String, Color) rowWorkLabel(
  BuildContext context,
  RowAgents agents,
  RowWork work,
) {
  final ws = context.ws;
  final session = agents.session;
  return switch (work) {
    RowWork(stage: .asks) => ('Waits for you', ws.textMuted),
    RowWork(stage: .starting) => ('Starting', ws.textMuted),
    RowWork(pairingRemoved: true) => ('Pairing removed', ws.warning),
    RowWork(stage: .untracked) => ('Outcome unknown', ws.textMuted),
    RowWork(stage: .waiting) => ('Waiting for ${work.hostName}', ws.textMuted),
    RowWork(stage: .canceling) => ('Canceling', ws.textMuted),
    RowWork(stage: .refused) => (RowNews.refused.word, ws.danger),
    RowWork(stage: .queued) => ('Queued', ws.textMuted),
    RowWork(stage: .stopped) => ('Stopped', ws.textMuted),
    RowWork(stage: .offline) => ('Offline', ws.textMuted),
    RowWork(stage: .elsewhere) => ('on ${work.hostName}', ws.textMuted),
    RowWork(stage: .archived) => ('Archived', ws.textMuted),
    RowWork(stage: .deleted) => ('Deleted', ws.textMuted),
    RowWork(stage: .unknown) => ('', ws.textMuted),
    _ when agents.newsOf(work) == .completed => (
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
  RowWork(stage: .refused, :final start?) => start.refused!,
  RowWork(stage: .starting, start: null) =>
    '${work.hostName} has taken it. The agent is about to begin.',
  RowWork(stage: .starting) =>
    '${work.hostName} has not answered yet. Nothing is written until it does.',
  RowWork(pairingRemoved: true) =>
    'The original pairing with ${work.hostName} was permanently removed.',
  RowWork(stage: .waiting) =>
    '${work.hostName} is not connected. The agent starts by itself once it '
        'answers${work.start?.row == null ? '' : ', if the row still meets the conditions'}.',
  RowWork(stage: .canceling) =>
    '${work.hostName} may have taken it already. Liquid stops it once it '
        'answers.',
  RowWork(stage: .queued, :final ahead) =>
    '$ahead ${ahead == 1 ? 'message' : 'messages'} before it',
  RowWork(stage: .offline) =>
    '${work.hostName} is not connected. The state returns with it.',
  RowWork(stage: .elsewhere) =>
    'This device is not linked to ${work.hostName}. Link it in Settings › '
        'Agent hosts.',
  RowWork(stage: .deleted) => 'This thread is no longer on ${work.hostName}.',
  RowWork(:final listed?) =>
    'Open the thread “${titled(listed.thread.title)}” on ${work.hostName}',
  _ => 'Open the thread on ${work.hostName}',
};

class const AgentCell({
  super.key,
  required final WorkspaceState state,
  required final String table,
  required final String row,
  required final String title,
  required final BridgeWorker? worker,
  required final List<BridgeField> fields,
  final VoidCallback? onRemove,
  final EdgeInsets gap = .zero,
  final Widget empty = const SizedBox.shrink(),
}) extends StatelessWidget {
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
      listenable: .merge([agents, state.localModel]),
      builder: (context, _) {
        final work = agents.follow(table, row, worker, title);
        if (work == null) return _unassigned(context);
        return Padding(
          padding: gap,
          child: work.stage == .asks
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
    mainAxisSize: .min,
    spacing: WsMetrics.space2,
    children: [
      Flexible(
        child: Tooltip(
          message: switch (start.shows) {
            final field? when start.unread =>
              'A Source used by “${titled(field)}” cannot be read.',
            null when start.unread => 'A Source this row uses cannot be read.',
            null => 'This row comes from outside.',
            final field =>
              'The agent would read text from outside in “${titled(field)}”.',
          },
          child: cellText(
            [
              'Waits for you',
              if (start.shows case final field?)
                start.unread
                    ? 'cannot read Source: ${titled(field)}'
                    : 'shows text from outside: ${titled(field)}'
              else if (start.unread)
                'cannot read Source',
            ].join(' · '),
            style: TextStyle(color: context.ws.textMuted),
          ),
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
        active:
            work.stage == .working &&
            work.listed?.thread.placement.workingSinceMs != null,
        since: work.listed?.thread.placement.workingSinceMs,
        clock: agents.session.clock,
        builder: (context) {
          final (state, color) = rowWorkLabel(context, agents, work);
          final label = [
            if (state.isNotEmpty) state,
            if (work.rows > 1) '${work.rows} rows',
          ].join(' · ');
          if (work.stage == .untracked) {
            return _face(context, work.agent, label, color);
          }
          return Tooltip(
            message: _tip(work),
            child: Semantics(
              button: true,
              label:
                  'Agent: ${work.agent?.name ?? 'thread'}'
                  '${label.isEmpty ? '' : ', $label'}',
              child: CallbackShortcuts(
                bindings: {
                  for (final key in const [
                    SingleActivator(.f10, shift: true),
                    SingleActivator(.contextMenu),
                  ])
                    key: () => _menu(context, agents, work, _under(context)),
                },
                child: MenuGesture(
                  key: ValueKey((
                    table,
                    row,
                    work.worker?.thread,
                    work.start?.thread,
                  )),
                  excludeFromSemantics: true,
                  onSecondaryTapUp: (details) =>
                      _menu(context, agents, work, details.globalPosition),
                  child: InkWell(
                    borderRadius: .circular(WsMetrics.radius),
                    onTap: () => openRowWork(agents, work, () {
                      _menu(context, agents, work, _under(context));
                    }),
                    child: ExcludeSemantics(
                      child: _face(context, work.agent, label, color),
                    ),
                  ),
                ),
              ),
            ),
          );
        },
      );

  static Offset _under(BuildContext context) {
    final box = context.findRenderObject()! as RenderBox;
    return box.localToGlobal(box.size.bottomLeft(.zero));
  }

  void _menu(BuildContext context, RowAgents agents, RowWork work, Offset at) =>
      unawaited(() async {
        final chosen = await showContextMenu<VoidCallback>(context, at, (
          choose,
        ) {
          if (work case RowWork(pairingRemoved: true, :final start?)) {
            return [
              MenuRow(
                label: 'Stop local tracking…',
                danger: true,
                onTap: () => choose(() {
                  if (context.mounted) {
                    unawaited(askStopTracking(context, agents, start));
                  }
                }),
              ),
            ];
          }
          MenuRow entry(String label, VoidCallback run) =>
              MenuRow(label: label, onTap: () => choose(run));
          return [
            if (work.worker case final worker?)
              entry('Open thread', () => unawaited(agents.openWorker(worker))),
            if (work case RowWork(stage: .refused, :final start?))
              entry(
                forAll('Try again', agents.startsWith(start).length),
                () => agents.retry(start),
              ),
            if (work case RowWork(stage: .starting || .waiting, :final start?))
              entry('Cancel start', () => unawaited(agents.cancel(start))),
            if (work case RowWork(stage: .queued, :final worker?))
              entry('Remove from queue', () => unawaited(agents.stop(worker))),
            if (work
                case RowWork(stage: .working, :final worker?, :final listed?)
                when listed.thread.running)
              entry(
                forAll('Stop', work.rows),
                () => unawaited(agents.stop(worker)),
              ),
            if (work case RowWork(stage: .refused || .canceling, :final start?))
              entry('Dismiss', () => agents.dismiss(start)),
            if ((work.worker, onRemove) case (_?, final remove?))
              entry('Remove from row', remove),
          ];
        });
        chosen?.call();
      }());

  Widget _face(
    BuildContext context,
    NamedAgent? agent,
    String label,
    Color color,
  ) {
    final ws = context.ws;
    return SizedBox(
      height: 22,
      child: Row(
        mainAxisSize: .min,
        spacing: WsMetrics.space2,
        children: [
          agent == null
              ? Icon(LucideIcons.messagesSquare, size: 14, color: ws.textMuted)
              : agentFace(
                      state.rowAgents?.session.agents.list.value ?? const [],
                      agent.id,
                    ) ??
                    AgentIcon(title: agent.name),
          Flexible(child: cellText(agent?.name ?? 'Thread')),
          if (label.isNotEmpty)
            Flexible(
              child: cellText(
                label,
                style: TextStyle(
                  color: color,
                  fontFeatures: const [.tabularFigures()],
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

bool heldByAgent(
  WorkspaceState state,
  String table,
  BridgeRow row,
  BridgeField field,
) =>
    state.automations.value.any(
      (automation) =>
          automation.setup.trigger?.kind == .clicked &&
          automation.setup.trigger?.field == field.id &&
          assignsRows(automation.setup),
    ) &&
    (state.rowAgents?.of(table, row.id, workerOn(row))?.busy ?? false);

class const RowButton({
  super.key,
  required final WorkspaceState state,
  required final String table,
  required final BridgeRow row,
  required final BridgeField field,
  final EdgeInsets gap = .zero,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final button = _ButtonFocus(
      child: Padding(
        padding: gap,
        child: CellButton(
          label: field.name,
          onPressed: () => unawaited(state.press(table, row.id, field.id)),
        ),
      ),
    );
    final agents = state.rowAgents;
    if (agents == null) return button;
    return ListenableBuilder(
      listenable: .merge([agents, state.automations]),
      builder: (context, _) => heldByAgent(state, table, row, field)
          ? const SizedBox.shrink()
          : button,
    );
  }
}

class const _ButtonFocus({required final Widget child}) extends StatefulWidget {
  @override
  State<_ButtonFocus> createState() => _ButtonFocusState();
}

class _ButtonFocusState() extends State<_ButtonFocus> with Owns {
  late final _node = own(FocusNode(canRequestFocus: false));

  @override
  void deactivate() {
    if (_node.hasFocus) _node.unfocus();
    super.deactivate();
  }

  @override
  Widget build(BuildContext context) =>
      Focus.withExternalFocusNode(focusNode: _node, child: widget.child);
}
