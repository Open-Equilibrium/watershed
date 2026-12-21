import 'dart:math' as math;

import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart';
import '../rust/api/thread.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'ticking.dart';

class TurnFold extends StatelessWidget {
  const TurnFold({
    super.key,
    required this.label,
    required this.open,
    required this.onToggle,
  });

  final String label;
  final bool open;
  final VoidCallback onToggle;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      margin: const EdgeInsets.only(bottom: WsMetrics.space2),
      padding: const EdgeInsets.only(
        top: WsMetrics.space1,
        bottom: WsMetrics.space2,
      ),
      decoration: ruledBox(ws),
      alignment: Alignment.centerLeft,
      child: Semantics(
        button: true,
        expanded: open,
        child: InkWell(
          borderRadius: BorderRadius.circular(WsMetrics.radius),
          onTap: onToggle,
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space1),
            child: Row(
              mainAxisSize: MainAxisSize.min,
              spacing: WsMetrics.space1,
              children: [
                Text(
                  label,
                  style: TextStyle(
                    color: ws.textMuted,
                    fontSize: WsMetrics.fsCompact,
                    fontFeatures: const [FontFeature.tabularFigures()],
                  ),
                ),
                Icon(
                  open ? LucideIcons.chevronDown : LucideIcons.chevronRight,
                  size: 14,
                  color: ws.textMuted,
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

class TurnChanges extends StatelessWidget {
  const TurnChanges({
    super.key,
    required this.turn,
    this.onOpenDiff,
    this.onRevert,
  });

  final BridgeTurn turn;
  final VoidCallback? onOpenDiff;

  final VoidCallback? onRevert;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final files = turn.files;
    final style = compactStyle(ws.textMuted);
    return Row(
      children: [
        Text('$files changed file${files == 1 ? '' : 's'}', style: style),
        const SizedBox(width: WsMetrics.space4),
        Text('+${turn.added}', style: style.copyWith(color: ws.success)),
        const SizedBox(width: WsMetrics.space2),
        Text('−${turn.removed}', style: style.copyWith(color: ws.danger)),
        if (onOpenDiff case final open?) ...[
          const SizedBox(width: WsMetrics.space3),
          GhostButton(label: 'Open diff', onPressed: open),
        ],
        if (onRevert case final revert?) ...[
          const SizedBox(width: WsMetrics.space1),
          Flexible(
            child: GhostButton(
              label: 'Revert files to before this turn…',
              icon: LucideIcons.undo2,
              onPressed: revert,
            ),
          ),
        ],
      ],
    );
  }
}

class WorkingRow extends StatelessWidget {
  const WorkingRow({super.key, this.startedMs, this.awaiting});

  final int? startedMs;
  final String? awaiting;

  @override
  Widget build(BuildContext context) => Ticking(
    builder: (context) =>
        Text(awaiting ?? _elapsed(), style: compactStyle(context.ws.textMuted)),
  );

  String _elapsed() {
    final started = startedMs;
    if (started == null) return 'Working...';
    final seconds = math.max(
      0,
      (DateTime.now().millisecondsSinceEpoch - started) ~/ 1000,
    );
    return 'Working for ${seconds < 60 ? '${seconds}s' : formatDuration(seconds * 1000)}';
  }
}
