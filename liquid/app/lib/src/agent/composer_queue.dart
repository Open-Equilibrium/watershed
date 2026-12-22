import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/thread.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

class _QueueIcon extends StatelessWidget {
  const _QueueIcon({
    required this.icon,
    required this.message,
    required this.onTap,
  });

  final IconData icon;
  final String message;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) => Tooltip(
    message: message,
    child: InkWell(
      onTap: onTap,
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space2),
        child: Icon(icon, size: 12, color: context.ws.textFaint),
      ),
    ),
  );
}

const _visibleTurns = 3;
const _maxHeight = 168.0;

class ComposerQueue extends StatefulWidget {
  const ComposerQueue({
    super.key,
    required this.thread,
    required this.turns,
    required this.editing,
    required this.onEdit,
    required this.onCancelEdit,
  });

  final ThreadSession thread;
  final List<BridgeTurn> turns;

  final BridgeTurn? editing;
  final ValueChanged<BridgeTurn> onEdit;
  final VoidCallback onCancelEdit;

  @override
  State<ComposerQueue> createState() => _ComposerQueueState();
}

class _ComposerQueueState extends State<ComposerQueue> {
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
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        ConstrainedBox(
          constraints: const BoxConstraints(maxHeight: _maxHeight),
          child: SingleChildScrollView(
            child: Column(
              children: [
                for (final (index, turn) in _shown.indexed)
                  _row(context, index, turn),
              ],
            ),
          ),
        ),
        if (turns.length > _visibleTurns)
          Align(
            alignment: Alignment.centerRight,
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

  Widget _row(BuildContext context, int index, BridgeTurn turn) {
    final ws = context.ws;
    final small = smallStyle(ws.textFaint);
    final thread = widget.thread;
    return Row(
      key: ValueKey(turn.number),
      children: [
        Expanded(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              ValueListenableBuilder(
                valueListenable: thread.savingQueued,
                builder: (context, saving, _) => Text(
                  saving.contains(turn.number)
                      ? 'Saving'
                      : 'Queued message ${index + 1} of '
                            '${widget.turns.length}, not sent',
                  style: small,
                ),
              ),
              Text(
                turn.prompt,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: compactStyle(ws.textMuted),
              ),
            ],
          ),
        ),
        if (turn.number == widget.editing?.number) ...[
          Text('Editing in the composer', style: small),
          GhostButton(label: 'Cancel', onPressed: widget.onCancelEdit),
        ] else ...[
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
