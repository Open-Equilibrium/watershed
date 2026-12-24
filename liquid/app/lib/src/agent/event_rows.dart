import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart';
import '../rust/api/timeline.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import 'chat_settings.dart';
import 'handoff_request_card.dart';
import 'link_request_card.dart';
import 'side_thread_trigger.dart';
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
  .subagent => !eventRests(event) || event.state == .failed,
  .compaction => false,
  _ => true,
};

String _stateWord(BridgeChatEventState state) => switch (state) {
  .queued => 'Queued',
  .running => 'Running',
  .waiting => 'Waiting',
  .idle => 'Idle · resumable',
  .completed => 'Completed',
  .failed => 'Failed',
  .stopped => 'Stopped',
};

String _compaction(BridgeChatEvent event) => switch (event.state) {
  .failed => 'Context compaction failed',
  .stopped => 'Context compaction stopped',
  .completed || .idle => switch ((event.tokensBefore, event.tokensAfter)) {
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

String _linkAnswer(BridgeChatEvent event) => switch (event.source) {
  'pending' when event.link != null => 'Dismissed',
  'pending' => 'Waiting in the original thread',
  'linked' when event.to != null => 'Linked ${event.to}',
  'linked' => 'Linked',
  'declined' => 'Declined',
  'failed' => 'Could not link',
  _ => 'Closed',
};

String eventLabel(BridgeChatEvent event) => switch (event.kind) {
  .compaction => _compaction(event),
  .interrupted => 'Run interrupted',
  .handoff => 'Context handoff',
  .fork => 'Conversation fork',
  .forkedFrom => 'Forked from conversation',
  .threadCreated =>
    event.title == null ? 'Created thread' : 'Created thread · ${event.title}',
  .subagent => event.title ?? 'Subagent',
  .questions => 'Answered questions',
  .handoffRequest => 'Move this thread · ${_moveAnswer(event)}',
  .linkRequest => 'Link an agent host · ${_linkAnswer(event)}',
  .notification || .other => event.title ?? 'Update',
};

IconData _icon(BridgeChatEvent event) => switch (event.kind) {
  .compaction =>
    event.state == .failed ? LucideIcons.circleAlert : LucideIcons.minimize2,
  .interrupted => LucideIcons.circleStop,
  .handoff => LucideIcons.arrowRightLeft,
  .fork || .forkedFrom => LucideIcons.gitFork,
  .threadCreated => LucideIcons.messagesSquare,
  .subagent => LucideIcons.bot,
  .questions => LucideIcons.messageCircle,
  .handoffRequest || .linkRequest => switch (event.state) {
    .completed => LucideIcons.check,
    .failed => LucideIcons.circleAlert,
    .stopped => LucideIcons.minus,
    _ => LucideIcons.lock,
  },
  .notification when event.state == .failed => LucideIcons.circleAlert,
  .notification => switch (event.source) {
    'subagent' || 'delegated_task' => LucideIcons.bot,
    'command' => LucideIcons.terminal,
    'monitor' => LucideIcons.eye,
    _ => LucideIcons.zap,
  },
  .other => LucideIcons.zap,
};

String? _note(BridgeChatEvent event) => switch (event.kind) {
  .handoff when event.to != null =>
    event.from.isEmpty ? event.to : '${event.from.join(', ')} → ${event.to}',
  .compaction when event.state != .failed => null,
  .linkRequest when event.source == 'pending' => null,
  _ => event.note,
};

({String shown, String spoken})? _action(BridgeChatEvent event) =>
    event.thread == null
    ? null
    : switch (event.kind) {
        .fork => (shown: 'Open fork', spoken: 'Open fork'),
        .forkedFrom => (
          shown: 'Open source conversation',
          spoken: 'Open source conversation',
        ),
        .threadCreated => (
          shown: 'Open chat',
          spoken: 'Open ${event.title ?? 'created thread'}',
        ),
        _ => (shown: 'Open subagent', spoken: 'Open subagent thread'),
      };

class const EventRow({
  super.key,
  required final SessionState state,
  required final ItemView item,
  required final void Function(String thread, [SideThreadIntent? intent])?
  onOpenThread,
  final VoidCallback? onRetry,
}) extends StatefulWidget {
  @override
  State<EventRow> createState() => _EventRowState();
}

class _EventRowState() extends State<EventRow> {
  var _open = false;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: .merge([
      widget.item.facts,
      widget.item.outcome,
      widget.state.dismissedLinks,
    ]),
    builder: (context, _) {
      final event = widget.item.facts.value.event;
      if (event == null) return const SizedBox.shrink();
      final state = widget.state;
      return switch (event) {
        BridgeChatEvent(:final request?) when !state.thread.readOnly =>
          HandoffRequestCard(state: state, event: event, request: request),
        BridgeChatEvent(:final link?)
            when !state.thread.readOnly &&
                !state.dismissedLinks.value.contains(link) =>
          LinkRequestCard(state: state, event: event, request: link),
        _ => _row(context, event),
      };
    },
  );

  Widget _row(BuildContext context, BridgeChatEvent event) {
    final ws = context.ws;
    final style = compactStyle(ws.textMuted);
    final small = smallStyle(ws.textMuted);
    final failed = event.state == .failed;
    final note = _note(event)?.trim() ?? '';
    final openThread = widget.onOpenThread;
    final action = openThread == null ? null : _action(event);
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
        overflow: _open ? null : .ellipsis,
        style: style,
      ),
      trailing: [
        if (event.kind == .subagent) ...[
          Text(_stateWord(event.state), style: small),
          ?_elapsed(event),
        ],
        if (!eventRests(event) && event.kind == .compaction)
          Icon(LucideIcons.loader, size: 14, color: ws.textFaint),
        if (widget.onRetry case final retry?)
          GhostButton(
            icon: LucideIcons.rotateCcw,
            label: 'Retry',
            onPressed: retry,
          ),
        if (action != null)
          Semantics(
            label: action.spoken,
            excludeSemantics: action.spoken != action.shown,
            child: SideThreadTrigger(
              onOpen: event.kind == .subagent
                  ? (intent) => openThread!(event.thread!, intent)
                  : null,
              builder: (context, open) => GhostButton(
                label: action.shown,
                onPressed: open ?? () => openThread!(event.thread!),
              ),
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
      since: since,
      builder: (context) => Text(
        formatWorkingDuration(DateTime.now().millisecondsSinceEpoch - since),
        style: style,
      ),
    );
  }
}
