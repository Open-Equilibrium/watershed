import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/attachments.dart';
import '../rust/api/thread.dart';
import '../session/assistant_citation.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../waits.dart';
import 'composer_attachments.dart';
import 'sent_files.dart';
import 'sent_text.dart';

class const _QueueIcon({
  required final IconData icon,
  required final String message,
  required final VoidCallback? onTap,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Tooltip(
    message: message,
    child: InkButton(
      onTap: onTap,
      child: Padding(
        padding: const .symmetric(horizontal: WsMetrics.space2),
        child: Icon(
          icon,
          size: 12,
          color: onTap == null ? context.ws.border : context.ws.textFaint,
        ),
      ),
    ),
  );
}

final _references = RegExp(
  r'!?\[([^\[\]\n]{0,512})\]\(t3-context://v1/[^\s)]{1,200}\)',
);

String queuedPrompt(BridgeTurn turn) =>
    turn.prompt == attachmentOnlyPrompt ? '' : turn.prompt;

String _readable(BridgeTurn turn) {
  var text = queuedPrompt(turn);
  for (final cite in assistantCitationsIn(text).reversed) {
    text = text.replaceRange(cite.start, cite.end, cite.citation.label);
  }
  return sentPlainText(text.replaceAllMapped(_references, (match) => match[1]!))
      .trim();
}

const _thumbnail = 32.0;
const _narrow = 400.0;
const _visibleTurns = 3;
const _maxHeight = 168.0;

class const ComposerQueue({
  super.key,
  required final SessionState state,
  required final List<BridgeTurn> turns,
  required final BridgeTurn? editing,
  required final ValueChanged<BridgeTurn> onEdit,
  required final VoidCallback onCancelEdit,
}) extends StatefulWidget {
  @override
  State<ComposerQueue> createState() => _ComposerQueueState();
}

class _ComposerQueueState() extends State<ComposerQueue> with Waits {
  var _showAll = false;

  List<BridgeTurn> get _shown =>
      _showAll || widget.turns.length <= _visibleTurns
      ? widget.turns
      : widget.turns.sublist(0, _visibleTurns - 1);

  @override
  void didUpdateWidget(ComposerQueue oldWidget) {
    super.didUpdateWidget(oldWidget);
    final editing = widget.editing?.number;
    if (editing != null &&
        editing != oldWidget.editing?.number &&
        !_shown.any((turn) => turn.number == editing)) {
      _showAll = true;
    }
  }

  @override
  Widget build(BuildContext context) {
    final turns = widget.turns;
    final drafts = widget.state.composerDrafts;
    return Column(
      mainAxisSize: .min,
      crossAxisAlignment: .stretch,
      children: [
        ConstrainedBox(
          constraints: const BoxConstraints(maxHeight: _maxHeight),
          child: SingleChildScrollView(
            child: LayoutBuilder(
              builder: (context, room) => Column(
                children: [
                  for (final message in drafts.waiting)
                    Row(
                      children: [
                        Expanded(
                          child: OneLine(
                            message.preview,
                            compactStyle(context.ws.textMuted),
                          ),
                        ),
                        _QueueIcon(
                          icon: LucideIcons.pencil,
                          message: drafts.canRecover
                              ? 'Edit in the composer'
                              : 'Finish the current draft first',
                          onTap: drafts.canRecover
                              ? () => drafts.recover(message)
                              : null,
                        ),
                      ],
                    ),
                  for (final (index, turn) in _shown.indexed)
                    _row(context, index, turn, narrow: room.maxWidth < _narrow),
                ],
              ),
            ),
          ),
        ),
        if (turns.length > _visibleTurns)
          Align(
            alignment: .centerRight,
            child: GhostButton(
              label: _showAll
                  ? 'Show fewer'
                  : 'Show all ${turns.length} queued',
              icon: _showAll ? LucideIcons.chevronUp : LucideIcons.chevronDown,
              onPressed: () => setState(() => _showAll = !_showAll),
            ),
          ),
      ],
    );
  }

  Future<void> _move(int index, int by) async {
    final turns = widget.turns;
    if (by > 0 && index == _shown.length - 1) _showAll = true;
    final before = index + (by < 0 ? -1 : 2);
    await waitFor(
      () => widget.state.thread.moveQueued(
        turns[index],
        before < turns.length ? turns[before] : null,
      ),
    );
  }

  Widget? _source(BuildContext context, BridgeQueuedMessage? queued) {
    if (queued == null) return null;
    final state = widget.state;
    final thread = state.thread;
    final sender = queued.thread;
    final environment = queued.environment;
    final (icon, label) = switch (queued.source) {
      .routine => (
        LucideIcons.calendarClock,
        thread.automations.value
                .where((task) => task.id == queued.routine)
                .firstOrNull
                ?.title ??
            'Automation',
      ),
      .agent => (
        LucideIcons.messagesSquare,
        state.listedThread(sender, thread.host)?.thread.title ??
            queued.title ??
            'Agent',
      ),
      .host => (LucideIcons.bot, 'Sent by T3 Code'),
      .user || .completion => (null, ''),
    };
    if (icon == null) return null;
    final ws = context.ws;
    final routine = queued.routine;
    final (String, VoidCallback)? opens = switch (queued.source) {
      .agent when sender != null => (
        'Open thread',
        () => unawaited(
          environment == null
              ? thread.openRelated(sender)
              : state.openSource(sender, environment: environment),
        ),
      ),
      .routine when routine != null => (
        'Open automation',
        () => state.taskAsked.value = (address: thread.address, task: routine),
      ),
      _ => null,
    };
    final line = Row(
      mainAxisSize: .min,
      spacing: WsMetrics.space1,
      children: [
        Icon(icon, size: 12, color: ws.textFaint),
        Flexible(child: OneLine(label, smallStyle(ws.textMuted))),
      ],
    );
    if (opens == null) return line;
    final (tooltip, open) = opens;
    return Tooltip(
      message: tooltip,
      child: InkButton(onTap: open, child: line),
    );
  }

  Widget _message(BuildContext context, BridgeTurn turn) {
    final files = turn.queued?.files ?? const <BridgeAttachment>[];
    final pictures = [
      for (final file in files)
        if (file.kind == .image) file,
    ];
    final prompt = _readable(turn);
    final text = prompt.isNotEmpty
        ? prompt
        : [
            for (final file in files)
              if (file.kind != .image) file.shown,
          ].join(', ');
    return Column(
      crossAxisAlignment: .start,
      spacing: WsMetrics.space1,
      children: [
        if (pictures.isNotEmpty)
          Wrap(
            spacing: WsMetrics.space1,
            runSpacing: WsMetrics.space1,
            children: [
              for (var index = 0; index < pictures.length; index++)
                SentPicture(
                  widget.state,
                  pictures,
                  index,
                  width: _thumbnail,
                  height: _thumbnail,
                  fit: .cover,
                ),
            ],
          ),
        if (text.isNotEmpty) OneLine(text, compactStyle(context.ws.textMuted)),
      ],
    );
  }

  Widget _row(
    BuildContext context,
    int index,
    BridgeTurn turn, {
    required bool narrow,
  }) {
    final ws = context.ws;
    final small = smallStyle(ws.textFaint);
    final thread = widget.state.thread;
    final last = widget.turns.length - 1;
    return Row(
      key: ValueKey(turn.number),
      children: [
        Expanded(
          child: Column(
            crossAxisAlignment: .start,
            children: [
              Text(
                widget.state.composerDrafts.savingEdit &&
                        turn.number == widget.editing?.number
                    ? 'Saving'
                    : 'Queued message ${index + 1} of '
                          '${widget.turns.length}, not sent',
                style: small,
              ),
              ?_source(context, turn.queued),
              _message(context, turn),
            ],
          ),
        ),
        if (turn.number == widget.editing?.number) ...[
          Text('Editing in the composer', style: small),
          GhostButton(label: 'Cancel', onPressed: widget.onCancelEdit),
        ] else ...[
          if (last > 0) ...[
            _QueueIcon(
              icon: LucideIcons.chevronUp,
              message: 'Move up',
              onTap: waiting || index == 0
                  ? null
                  : () => unawaited(_move(index, -1)),
            ),
            _QueueIcon(
              icon: LucideIcons.chevronDown,
              message: 'Move down',
              onTap: waiting || index == last
                  ? null
                  : () => unawaited(_move(index, 1)),
            ),
          ],
          if (narrow)
            _QueueIcon(
              icon: LucideIcons.arrowUp,
              message: 'Send now',
              onTap: () => unawaited(thread.sendQueuedNow(turn)),
            )
          else
            GhostButton(
              label: 'Send now',
              icon: LucideIcons.arrowUp,
              onPressed: () => unawaited(thread.sendQueuedNow(turn)),
            ),
          _QueueIcon(
            icon: LucideIcons.pencil,
            message: 'Edit in the composer',
            onTap: () => widget.onEdit(turn),
          ),
          _QueueIcon(
            icon: LucideIcons.x,
            message: 'Remove from queue',
            onTap: () => unawaited(thread.cancelQueued(turn)),
          ),
        ],
      ],
    );
  }
}
