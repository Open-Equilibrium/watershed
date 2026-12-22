import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart';
import '../rust/api/timeline.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import 'handoff_request_card.dart';
import 'ticking.dart';
import 'work_rows.dart';

const _resting = {
  BridgeChatEventState.idle,
  BridgeChatEventState.completed,
  BridgeChatEventState.failed,
  BridgeChatEventState.stopped,
};

bool eventRests(BridgeChatEvent event) => _resting.contains(event.state);

bool eventStays(BridgeChatEvent event) => switch (event.kind) {
  BridgeChatEventKind.subagent =>
    !eventRests(event) || event.state == BridgeChatEventState.failed,
  BridgeChatEventKind.compaction => false,
  _ => true,
};

String _stateWord(BridgeChatEventState state) => switch (state) {
  BridgeChatEventState.queued => 'Queued',
  BridgeChatEventState.running => 'Running',
  BridgeChatEventState.waiting => 'Waiting',
  BridgeChatEventState.idle => 'Idle · resumable',
  BridgeChatEventState.completed => 'Completed',
  BridgeChatEventState.failed => 'Failed',
  BridgeChatEventState.stopped => 'Stopped',
};

String _compaction(BridgeChatEvent event) => switch (event.state) {
  BridgeChatEventState.failed => 'Context compaction failed',
  BridgeChatEventState.stopped => 'Context compaction stopped',
  BridgeChatEventState.completed || BridgeChatEventState.idle => switch ((
    event.tokensBefore,
    event.tokensAfter,
  )) {
    (final before?, final after?) =>
      'Context compacted ${formatTokens(before.toInt())} → '
          '${formatTokens(after.toInt())} tokens',
    _ => 'Context compacted',
  },
  _ => 'Compacting context',
};

String _moveAnswer(BridgeChatEvent event) => switch (event.source) {
  'pending' => 'Waiting in the original thread',
  'accepted' when event.to != null => 'Accepted for ${event.to}',
  'accepted' => 'Accepted',
  'declined' => 'Declined',
  _ => 'Closed',
};

String eventLabel(BridgeChatEvent event) => switch (event.kind) {
  BridgeChatEventKind.compaction => _compaction(event),
  BridgeChatEventKind.interrupted => 'Run interrupted',
  BridgeChatEventKind.handoff => 'Context handoff',
  BridgeChatEventKind.fork => 'Conversation fork',
  BridgeChatEventKind.forkedFrom => 'Forked from conversation',
  BridgeChatEventKind.threadCreated =>
    event.title == null ? 'Created thread' : 'Created thread · ${event.title}',
  BridgeChatEventKind.subagent => event.title ?? 'Subagent',
  BridgeChatEventKind.questions => 'Answered questions',
  BridgeChatEventKind.handoffRequest =>
    'Move this thread · ${_moveAnswer(event)}',
  BridgeChatEventKind.notification ||
  BridgeChatEventKind.other => event.title ?? 'Update',
};

IconData _icon(BridgeChatEvent event) => switch (event.kind) {
  BridgeChatEventKind.compaction =>
    event.state == BridgeChatEventState.failed
        ? LucideIcons.circleAlert
        : LucideIcons.minimize2,
  BridgeChatEventKind.interrupted => LucideIcons.circleStop,
  BridgeChatEventKind.handoff => LucideIcons.arrowRightLeft,
  BridgeChatEventKind.fork ||
  BridgeChatEventKind.forkedFrom => LucideIcons.gitFork,
  BridgeChatEventKind.threadCreated => LucideIcons.messagesSquare,
  BridgeChatEventKind.subagent => LucideIcons.bot,
  BridgeChatEventKind.questions => LucideIcons.messageCircle,
  BridgeChatEventKind.handoffRequest => switch (event.state) {
    BridgeChatEventState.completed => LucideIcons.check,
    BridgeChatEventState.failed => LucideIcons.circleAlert,
    BridgeChatEventState.stopped => LucideIcons.minus,
    _ => LucideIcons.lock,
  },
  BridgeChatEventKind.notification
      when event.state == BridgeChatEventState.failed =>
    LucideIcons.circleAlert,
  BridgeChatEventKind.notification => switch (event.source) {
    'subagent' || 'delegated_task' => LucideIcons.bot,
    'command' => LucideIcons.terminal,
    'monitor' => LucideIcons.eye,
    _ => LucideIcons.zap,
  },
  BridgeChatEventKind.other => LucideIcons.zap,
};

String? _note(BridgeChatEvent event) => switch (event.kind) {
  BridgeChatEventKind.handoff when event.to != null =>
    event.from.isEmpty ? event.to : '${event.from.join(', ')} → ${event.to}',
  BridgeChatEventKind.compaction
      when event.state != BridgeChatEventState.failed =>
    null,
  _ => event.note,
};

({String shown, String spoken})? _action(BridgeChatEvent event) =>
    event.thread == null
    ? null
    : switch (event.kind) {
        BridgeChatEventKind.fork => (shown: 'Open fork', spoken: 'Open fork'),
        BridgeChatEventKind.forkedFrom => (
          shown: 'Open source conversation',
          spoken: 'Open source conversation',
        ),
        BridgeChatEventKind.threadCreated => (
          shown: 'Open chat',
          spoken: 'Open ${event.title ?? 'created thread'}',
        ),
        _ => (shown: 'Open subagent', spoken: 'Open subagent thread'),
      };

class EventRow extends StatefulWidget {
  const EventRow({
    super.key,
    required this.state,
    required this.item,
    required this.onOpenThread,
  });

  final SessionState state;
  final ItemView item;
  final ValueChanged<String> onOpenThread;

  @override
  State<EventRow> createState() => _EventRowState();
}

class _EventRowState extends State<EventRow> {
  var _open = false;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([widget.item.facts, widget.item.outcome]),
    builder: (context, _) {
      final event = widget.item.facts.value.event;
      if (event == null) return const SizedBox.shrink();
      return switch (event.request) {
        final request? => HandoffRequestCard(
          state: widget.state,
          event: event,
          request: request,
        ),
        null => _row(context, event),
      };
    },
  );

  Widget _row(BuildContext context, BridgeChatEvent event) {
    final ws = context.ws;
    final style = compactStyle(ws.textMuted);
    final small = smallStyle(ws.textMuted);
    final failed = event.state == BridgeChatEventState.failed;
    final note = _note(event)?.trim() ?? '';
    final action = _action(event);
    final label = eventLabel(event);
    final color = failed ? ws.danger : null;
    return WorkLine(
      icon: _icon(event),
      color: color,
      open: _open,
      onTap: note.isEmpty ? null : () => setState(() => _open = !_open),
      label: Text.rich(
        TextSpan(
          children: [
            TextSpan(
              text: label,
              style: TextStyle(color: color ?? ws.text),
            ),
            if (note.isNotEmpty) TextSpan(text: '  $note'),
          ],
        ),
        maxLines: _open ? null : 1,
        overflow: _open ? null : TextOverflow.ellipsis,
        style: style,
      ),
      trailing: [
        if (event.kind == BridgeChatEventKind.subagent) ...[
          Text(_stateWord(event.state), style: small),
          ?_elapsed(event),
        ],
        if (!eventRests(event) && event.kind == BridgeChatEventKind.compaction)
          Icon(LucideIcons.loader, size: 14, color: ws.textFaint),
        if (action != null)
          Semantics(
            label: action.spoken,
            excludeSemantics: action.spoken != action.shown,
            child: GhostButton(
              label: action.shown,
              onPressed: () => widget.onOpenThread(event.thread!),
            ),
          ),
      ],
    );
  }

  Widget? _elapsed(BridgeChatEvent event) {
    final style = smallStyle(context.ws.textMuted);
    if (widget.item.outcome.value?.durationMs case final took?) {
      return Text(formatElapsed(took), style: style);
    }
    final since = widget.item.facts.value.atMs;
    if (since == null || eventRests(event)) return null;
    return Ticking(
      builder: (context) => Text(
        formatWorkingDuration(DateTime.now().millisecondsSinceEpoch - since),
        style: style,
      ),
    );
  }
}
