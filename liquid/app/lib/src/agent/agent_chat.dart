import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart';
import '../rust/api/agents.dart';
import '../session/agents_state.dart';
import '../session/routine_access.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'agent_dialogs.dart';
import 'agents_section.dart';
import 'apply_routine.dart';
import 'arrived_routines.dart';
import 'card_automations.dart';
import 'shown_chat.dart';
import '../owns.dart';
import '../told.dart';

class const ChatDivider({
  super.key,
  required final String label,
  final IconData? icon,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final line = Expanded(child: Divider(color: ws.border, height: 1));
    return Padding(
      padding: const .only(bottom: WsMetrics.space4),
      child: Row(
        spacing: WsMetrics.space3,
        children: [
          line,
          if (icon != null) SmallIcon(icon, ws.textFaint),
          Text(label, style: smallStyle(ws.textFaint)),
          line,
        ],
      ),
    );
  }
}

class const RoutineHeading({
  super.key,
  required final SessionState state,
  required final ItemView item,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final title =
        state.thread.automations.value
            .where((task) => task.id == item.routine)
            .firstOrNull
            ?.title ??
        'Automation';
    final started = state.thread.turns.value
        .where((turn) => turn.number == item.turn)
        .firstOrNull
        ?.startedMs;
    final when = started == null ? '' : ' · ${_when(started)}';
    return Padding(
      padding: const .only(bottom: WsMetrics.space2),
      child: Row(
        mainAxisAlignment: .end,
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

class const OpeningLine({
  super.key,
  required final SessionState state,
  required final ItemView item,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final name = state.agents.open.value?.name ?? 'an agent';
    final handoff = item.opening == .handoff;
    return Column(
      crossAxisAlignment: .start,
      spacing: WsMetrics.space3,
      children: [
        Text(
          handoff
              ? 'Continued from the earlier thread, with $name’s memory'
              : 'Started as $name',
          style: smallStyle(ws.textFaint),
        ),
        if (handoff) _EarlierThread(state: state),
      ],
    );
  }
}

class const _EarlierThread({required final SessionState state})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: .merge([state.agents.open, (state.main ?? state).recent]),
    builder: (context, _) {
      final hosted = state.agents.open.value;
      final earlier = hosted == null
          ? null
          : state.agents.before(hosted, state.thread.key.thread);
      if (hosted == null || earlier == null) return const SizedBox.shrink();
      return _TaskLine(
        'Any tasks created directly in T3 Code stay with the earlier thread',
        actions: [
          ActionLink(
            'Open earlier thread',
            onTap: () =>
                unawaited(state.agents.show(hosted, earlier.thread.id)),
          ),
        ],
      );
    },
  );
}

class const AgentTurnLines({
  super.key,
  required final SessionState state,
  required final int turn,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
    valueListenable: state.agents.changes,
    builder: (context, changes, _) {
      final thread = state.thread.session?.id;
      return AgentChangeLines(
        state: state,
        changes: [
          for (final change in changes)
            if (change.shownTurn == turn && change.shownIn == thread) change,
        ],
      );
    },
  );
}

class const AgentChangeLines({
  super.key,
  required final SessionState state,
  required final List<BridgeAgentChange> changes,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final hosted = state.agents.open.value;
    final agent = state.agents.reviewedIn(state.thread);
    final shown = [
      for (final change in changes)
        if (hosted != null || change.outsideLiquid) change,
    ];
    if (agent == null || shown.isEmpty) return const SizedBox.shrink();
    return Padding(
      padding: const .only(top: WsMetrics.space3),
      child: Column(
        spacing: WsMetrics.space1,
        children: [
          for (final change in shown)
            if (hosted == null || change.outsideLiquid)
              _OutsideNotice(
                key: ValueKey(change.id),
                state: state,
                agent: agent,
                hosted: hosted,
                change: change,
              )
            else
              _ChangeLine(state: state, hosted: hosted, change: change),
        ],
      ),
    );
  }
}

class const _OutsideNotice({
  super.key,
  required final SessionState state,
  required final ReviewedAgent agent,
  required final HostAgent? hosted,
  required final BridgeAgentChange change,
}) extends StatefulWidget {
  @override
  State<_OutsideNotice> createState() => _OutsideNoticeState();
}

class _OutsideNoticeState() extends State<_OutsideNotice> with Owns {
  late final _dismiss = own(FocusNode());
  late final _dismissed = own(FocusNode(skipTraversal: true));
  var _busy = false;

  @override
  void didUpdateWidget(_OutsideNotice old) {
    super.didUpdateWidget(old);
    if (!old.change.undone && widget.change.undone && _dismiss.hasFocus) {
      _dismissed.requestFocus();
    }
  }

  Future<void> _close() async {
    if (_busy) return;
    _busy = true;
    await widget.state.agents.undo(widget.agent, widget.change);
    _busy = false;
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final change = widget.change;
    return Told(
      _changedOutside,
      container: true,
      child: _TaskLine(
        _changedOutside,
        actions: [
          if (widget.hosted case final hosted?
              when !change.undone &&
                  hosted.agent.thread == widget.state.thread.key.thread)
            ActionLink(
              'Review…',
              key: Key('change-${change.id}-Review'),
              onTap: () =>
                  unawaited(reviewOutsideTasks(context, widget.state, hosted)),
            ),
          if (change.held)
            Focus(
              focusNode: _dismissed,
              child: Text(
                change.undone ? change.closed : 'Held',
                style: smallStyle(ws.textFaint),
              ),
            ),
          if (change.held && !change.undone)
            ActionLink(
              'Dismiss',
              key: Key('change-${change.id}-Dismiss'),
              focusNode: _dismiss,
              onTap: () => unawaited(_close()),
            ),
        ],
      ),
    );
  }
}

class const _ChangeLine({
  required final SessionState state,
  required final HostAgent hosted,
  required final BridgeAgentChange change,
}) extends StatelessWidget {
  Future<void> _apply(BuildContext context) async {
    if (change.kind == .routineAdded &&
        change.routineAccess != .full &&
        !await confirmApplyLimited(
          context,
          change,
          host: state.hostNameOf(hosted.address),
          zone: state.scheduledTasks.zoneOf(hosted.host),
        )) {
      return;
    }
    await state.agents.apply(hosted, change);
  }

  @override
  Widget build(BuildContext context) =>
      change.routine?.schedule.kind == .fixedTime
      ? ListenableBuilder(
          listenable: state.scheduledTasks,
          builder: (context, _) => _line(context),
        )
      : _line(context);

  Widget _line(BuildContext context) {
    final ws = context.ws;
    final agents = state.agents;
    final thread = state.thread;
    final routine = change.routine;
    String routineText(String what) => routine == null
        ? what
        : '$what: ${routine.title} · ${scheduleLabel(routine.schedule, state.scheduledTasks.zoneOf(hosted.host))}';
    final (icon, text) = switch (change.kind) {
      .name => (
        LucideIcons.pencil,
        change.before == null
            ? 'Named itself ${change.after}'
            : 'Renamed itself ${change.after}',
      ),
      .instructions => (
        LucideIcons.file,
        'Instructions saved · '
            '${'\n'.allMatches((change.after ?? '').trimRight()).length + 1} lines',
      ),
      .routineAdded => (
        LucideIcons.calendarClock,
        routineText('Automation added'),
      ),
      .routineRemoved => (
        LucideIcons.calendarClock,
        routineText('Automation removed'),
      ),
      .routineChanged => (
        LucideIcons.calendarClock,
        routineText('Automation changed'),
      ),
    };
    Widget action(String label, VoidCallback onTap) =>
        ActionLink(label, key: Key('change-${change.id}-$label'), onTap: onTap);
    final waiting = change.held && !change.undone;
    final limited =
        change.kind == .routineChanged &&
        !change.applies &&
        change.routineAccess == .limited;
    final live =
        !hosted.restricted &&
        !change.held &&
        change.kind == .routineAdded &&
        routine != null &&
        change.thread == thread.session?.id &&
        thread.automations.value.any(
          (task) =>
              task.id == routine.id && task.createdAt == routine.createdAt,
        );
    return Container(
      padding: const .symmetric(
        horizontal: WsMetrics.space4,
        vertical: WsMetrics.space2,
      ),
      decoration: BoxDecoration(
        color: ws.subtle,
        borderRadius: .circular(WsMetrics.radius),
        border: waiting ? .all(color: ws.warning) : null,
      ),
      child: Row(
        spacing: WsMetrics.space3,
        children: [
          SmallIcon(icon, waiting ? ws.warning : ws.textFaint),
          Expanded(
            child: Column(
              crossAxisAlignment: .start,
              children: [
                OneLine(
                  waiting ? 'Waiting for you · $text' : text,
                  compactStyle(ws.text),
                ),
                if (waiting && (hosted.restricted || limited))
                  Text(
                    'Cannot be applied without Full Access.',
                    style: smallStyle(ws.textMuted),
                  ),
              ],
            ),
          ),
          if (waiting) ...[
            action(
              'Discard',
              () => unawaited(agents.undo(hosted.reviewed, change)),
            ),
            if (change.applies && !hosted.restricted)
              action('Apply', () => unawaited(_apply(context))),
          ] else if (change.undone)
            Text(change.closed, style: smallStyle(ws.textFaint))
          else ...[
            if (change.kind == .name)
              action(
                'Rename',
                () => unawaited(showRenameAgent(context, agents, hosted)),
              ),
            if (change.kind == .instructions)
              action(
                'Open',
                () => unawaited(showEditInstructions(context, agents, hosted)),
              ),
            if (live)
              action('Run now', () => unawaited(thread.runAutomation(routine))),
            if (!hosted.restricted &&
                (change.kind != .routineChanged ||
                    change.routineAccess == .full) &&
                (change.kind != .name || change.before != null))
              action(
                'Undo',
                () => unawaited(agents.undo(hosted.reviewed, change)),
              ),
          ],
        ],
      ),
    );
  }
}

class const MentionBlock({
  super.key,
  required final SessionState state,
  required final BridgeMention mention,
}) extends StatelessWidget {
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
      padding: const .only(top: WsMetrics.space4),
      child: Column(
        crossAxisAlignment: .stretch,
        spacing: WsMetrics.space3,
        children: [
          Align(
            alignment: .centerRight,
            child: Container(
              padding: const .symmetric(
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
              Text(switch (mention.outcome) {
                'deleted' => 'thread was deleted',
                'failed' => 'failed to answer',
                'cancelled' || 'interrupted' => 'stopped answering',
                'rolled_back' => 'had its answer reverted',
                _ when mention.answered => 'answered from its thread',
                _ => 'is answering in its thread',
              }, style: smallStyle(ws.textFaint)),
              const Spacer(),
              if (hosted != null)
                ActionLink(
                  'Open',
                  onTap: () => unawaited(state.agents.show(hosted)),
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

class const _TaskLine(
  final String text, {
  final List<Widget> actions = const [],
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Container(
    padding: const .symmetric(
      horizontal: WsMetrics.space4,
      vertical: WsMetrics.space2,
    ),
    decoration: roundedBox(context.ws.subtle),
    child: Row(
      spacing: WsMetrics.space3,
      children: [
        SmallIcon(LucideIcons.calendarClock, context.ws.textFaint),
        Expanded(child: Text(text, style: compactStyle(context.ws.text))),
        ...actions,
      ],
    ),
  );
}

const _changedOutside =
    'Change detected for a scheduled task managed outside Liquid';
