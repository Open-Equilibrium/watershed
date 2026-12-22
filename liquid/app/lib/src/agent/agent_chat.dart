import 'dart:async';

import 'package:flutter/material.dart';

import '../format.dart';
import '../rust/api/agents.dart';
import '../rust/api/events.dart';
import '../session/agents_state.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'agent_dialogs.dart';
import 'agents_section.dart';
import 'card_automations.dart';

@immutable
class AgentExtras {
  const AgentExtras({
    this.divider = const {},
    this.lastOfTurn = const {},
    this.mentionsAfter = const {},
  });

  final Set<int> divider;
  final Set<int> lastOfTurn;
  final Map<int, List<BridgeMention>> mentionsAfter;
}

AgentExtras agentExtras(SessionState state, List<ItemView> items) {
  final started = {
    for (final turn in state.thread.turns.value) turn.number: turn.startedMs,
  };
  final lastOfTurn = <int>{};
  for (var index = 0; index < items.length; index++) {
    final item = items[index];
    if (index == items.length - 1 || items[index + 1].turn != item.turn) {
      lastOfTurn.add(item.id);
    }
  }
  final divider = <int>{};
  final visited = state.thread.lastVisit.value;
  if (state.agents.open.value != null && visited != null) {
    final first = items.indexed
        .where(
          (entry) =>
              entry.$2.kind == BridgeItemKind.userMessage &&
              (started[entry.$2.turn] ?? 0) > visited,
        )
        .firstOrNull;
    if (first != null && first.$1 > 0) divider.add(first.$2.id);
  }
  final mentionsAfter = <int, List<BridgeMention>>{};
  for (final mention in state.agents.mentions.value) {
    ItemView? anchor;
    for (final item in items) {
      final at = started[item.turn];
      if (at == null || at <= mention.createdMs) anchor = item;
    }
    final key = anchor?.id ?? (items.isEmpty ? 0 : items.first.id);
    (mentionsAfter[key] ??= []).add(mention);
  }
  return AgentExtras(
    divider: divider,
    lastOfTurn: lastOfTurn,
    mentionsAfter: mentionsAfter,
  );
}

class ChatDivider extends StatelessWidget {
  const ChatDivider({super.key, required this.label, this.icon});

  final String label;
  final IconData? icon;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final line = Expanded(child: Divider(color: ws.border, height: 1));
    return Padding(
      padding: const EdgeInsets.only(bottom: WsMetrics.space4),
      child: Row(
        spacing: WsMetrics.space3,
        children: [
          line,
          if (icon != null)
            Icon(icon, size: WsMetrics.iconSm, color: ws.textFaint),
          Text(label, style: smallStyle(ws.textFaint)),
          line,
        ],
      ),
    );
  }
}

class RoutineHeading extends StatelessWidget {
  const RoutineHeading({super.key, required this.state, required this.item});

  final SessionState state;
  final ItemView item;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final title =
        state.thread.automations.value
            .where((task) => task.id == item.routine)
            .firstOrNull
            ?.title ??
        'Routine';
    final started = state.thread.turns.value
        .where((turn) => turn.number == item.turn)
        .firstOrNull
        ?.startedMs;
    final when = started == null ? '' : ' · ${_when(started)}';
    return Padding(
      padding: const EdgeInsets.only(bottom: WsMetrics.space2),
      child: Row(
        mainAxisAlignment: MainAxisAlignment.end,
        spacing: WsMetrics.space2,
        children: [
          Icon(LucideIcons.calendarClock, size: 12, color: ws.textFaint),
          Text('$title$when', style: smallStyle(ws.textFaint)),
        ],
      ),
    );
  }
}

String _when(int ms) {
  final at = DateTime.fromMillisecondsSinceEpoch(ms);
  const days = ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun'];
  return '${days[at.weekday - 1]} ${formatClock(at)}';
}

class OpeningLine extends StatelessWidget {
  const OpeningLine({super.key, required this.state, required this.item});

  final SessionState state;
  final ItemView item;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final name = state.agents.open.value?.name ?? 'an agent';
    return Text(
      item.opening == BridgeOpening.handoff
          ? 'Continued from the earlier thread, with $name’s memory'
          : 'Started as $name',
      style: smallStyle(ws.textFaint),
    );
  }
}

class AgentTurnLines extends StatelessWidget {
  const AgentTurnLines({super.key, required this.state, required this.turn});

  final SessionState state;
  final int turn;

  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
    valueListenable: state.agents.changes,
    builder: (context, changes, _) {
      final thread = state.thread.session?.id;
      final hosted = state.agents.open.value;
      final shown = [
        for (final change in changes)
          if (change.turn == turn && change.thread == thread) change,
      ];
      if (hosted == null || shown.isEmpty) return const SizedBox.shrink();
      return Padding(
        padding: const EdgeInsets.only(top: WsMetrics.space3),
        child: Column(
          spacing: WsMetrics.space1,
          children: [
            for (final change in shown)
              _ChangeLine(state: state, hosted: hosted, change: change),
          ],
        ),
      );
    },
  );
}

class _ChangeLine extends StatelessWidget {
  const _ChangeLine({
    required this.state,
    required this.hosted,
    required this.change,
  });

  final SessionState state;
  final HostAgent hosted;
  final BridgeAgentChange change;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final agents = state.agents;
    final thread = state.thread;
    final routine = change.routine;
    String routineText(String what) => routine == null
        ? what
        : '$what: ${routine.title} · ${scheduleLabel(routine.schedule)}';
    final (icon, text) = switch (change.kind) {
      BridgeAgentChangeKind.name => (
        LucideIcons.pencil,
        change.before == null
            ? 'Named itself ${change.after}'
            : 'Renamed itself ${change.after}',
      ),
      BridgeAgentChangeKind.instructions => (
        LucideIcons.file,
        'Instructions saved · '
            '${'\n'.allMatches((change.after ?? '').trimRight()).length + 1} lines',
      ),
      BridgeAgentChangeKind.routineAdded => (
        LucideIcons.calendarClock,
        routineText('Routine added'),
      ),
      BridgeAgentChangeKind.routineRemoved => (
        LucideIcons.calendarClock,
        routineText('Routine removed'),
      ),
      BridgeAgentChangeKind.routineChanged => (
        LucideIcons.calendarClock,
        routineText('Routine changed'),
      ),
    };
    final link = smallStyle(ws.accent);
    Widget action(String label, VoidCallback onTap) => InkWell(
      key: Key('change-${change.id}-$label'),
      onTap: onTap,
      child: Text(label, style: link),
    );
    final waiting = change.held && !change.undone;
    final live =
        !change.held &&
        change.kind == BridgeAgentChangeKind.routineAdded &&
        routine != null &&
        thread.automations.value.any((task) => task.id == routine.id);
    return Container(
      padding: const EdgeInsets.symmetric(
        horizontal: WsMetrics.space4,
        vertical: WsMetrics.space2,
      ),
      decoration: BoxDecoration(
        color: ws.subtle,
        borderRadius: BorderRadius.circular(WsMetrics.radius),
        border: waiting ? Border.all(color: ws.warning) : null,
      ),
      child: Row(
        spacing: WsMetrics.space3,
        children: [
          Icon(
            icon,
            size: WsMetrics.iconSm,
            color: waiting ? ws.warning : ws.textFaint,
          ),
          Expanded(
            child: Text(
              waiting ? 'Waiting for you · $text' : text,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: compactStyle(ws.text),
            ),
          ),
          if (waiting) ...[
            action('Discard', () => unawaited(agents.undo(hosted, change))),
            action('Apply', () => unawaited(agents.apply(hosted, change))),
          ] else if (change.undone)
            Text(
              change.held ? 'Discarded' : 'Undone',
              style: smallStyle(ws.textFaint),
            )
          else ...[
            if (change.kind == BridgeAgentChangeKind.name)
              action(
                'Rename',
                () => unawaited(showRenameAgent(context, agents, hosted)),
              ),
            if (change.kind == BridgeAgentChangeKind.instructions)
              action(
                'Open',
                () => showEditInstructions(context, agents, hosted),
              ),
            if (live)
              action(
                'Run now',
                () => unawaited(thread.runAutomation(routine.id)),
              ),
            if (change.kind != BridgeAgentChangeKind.name ||
                change.before != null)
              action('Undo', () => unawaited(agents.undo(hosted, change))),
          ],
        ],
      ),
    );
  }
}

class MentionBlock extends StatelessWidget {
  const MentionBlock({super.key, required this.state, required this.mention});

  final SessionState state;
  final BridgeMention mention;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: state.agents.list,
    builder: (context, _) => _card(context),
  );

  Widget _card(BuildContext context) {
    final ws = context.ws;
    final prose = Theme.of(context).textTheme.bodyLarge;
    final hosted = state.agents.on(
      state.thread.host,
      (agent) => agent.id == mention.agent,
    );
    final title = hosted?.title ?? mention.title;
    return Padding(
      padding: const EdgeInsets.only(top: WsMetrics.space4),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: WsMetrics.space3,
        children: [
          Align(
            alignment: Alignment.centerRight,
            child: Container(
              padding: const EdgeInsets.symmetric(
                horizontal: WsMetrics.space5,
                vertical: WsMetrics.space4,
              ),
              decoration: roundedBox(ws.hover),
              child: Text('@${mention.name} ${mention.text}', style: prose),
            ),
          ),
          Row(
            spacing: WsMetrics.space2,
            children: [
              AgentIcon(
                title: title,
                icon: switch (hosted?.agent) {
                  final agent? => agent.named ? agent.icon : '',
                  null => mention.icon,
                },
              ),
              Text(title, style: compactStyle(ws.text, WsMetrics.fwSemibold)),
              Text(
                mention.answered
                    ? 'answered from its thread'
                    : 'is answering in its thread',
                style: smallStyle(ws.textFaint),
              ),
              const Spacer(),
              if (hosted != null)
                InkWell(
                  onTap: () => unawaited(state.agents.show(hosted)),
                  child: Text('Open', style: smallStyle(ws.accent)),
                ),
            ],
          ),
          if (mention.answer.isNotEmpty)
            SelectableText(mention.answer, style: prose),
        ],
      ),
    );
  }
}
