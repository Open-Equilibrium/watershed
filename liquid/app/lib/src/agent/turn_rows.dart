import 'dart:math' as math;

import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart';
import '../rust/api/thread.dart';
import '../rust/api/timeline.dart';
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
      child: _Disclosure(label: label, open: open, onToggle: onToggle),
    );
  }
}

class _Disclosure extends StatelessWidget {
  const _Disclosure({
    required this.label,
    required this.open,
    required this.onToggle,
  });

  final String label;
  final bool open;
  final VoidCallback onToggle;

  @override
  Widget build(BuildContext context) {
    final muted = context.ws.textMuted;
    return Semantics(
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
                  color: muted,
                  fontSize: WsMetrics.fsCompact,
                  fontFeatures: const [FontFeature.tabularFigures()],
                ),
              ),
              Icon(
                open ? LucideIcons.chevronDown : LucideIcons.chevronRight,
                size: 14,
                color: muted,
              ),
            ],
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
  const WorkingRow({
    super.key,
    this.startedMs,
    this.awaiting,
    this.phase,
    this.agents,
    this.open = true,
    this.onToggle,
    this.trailing,
  });

  final int? startedMs;
  final String? awaiting;
  final BridgeRunPhase? phase;
  final int? agents;
  final bool open;
  final VoidCallback? onToggle;
  final Widget? trailing;

  @override
  Widget build(BuildContext context) => switch (trailing) {
    final trailing? => Row(
      spacing: WsMetrics.space3,
      children: [
        Expanded(child: _working()),
        trailing,
      ],
    ),
    null => _working(),
  };

  Widget _working() => Ticking(
    builder: (context) {
      final label = awaiting ?? _label();
      final count = agents;
      if (count == null) {
        return Text(label, style: compactStyle(context.ws.textMuted));
      }
      return Align(
        alignment: Alignment.centerLeft,
        child: _Disclosure(
          label: open || count == 0
              ? label
              : '$label · ${plural(count, 'active agent')}',
          open: open,
          onToggle: onToggle!,
        ),
      );
    },
  );

  String _label() {
    if (phase == BridgeRunPhase.preparingWorktree) {
      return 'Setting up worktree…';
    }
    final compacting = phase == BridgeRunPhase.compacting;
    final started = startedMs;
    if (started == null) return compacting ? 'Compacting…' : 'Working...';
    final seconds = math.max(
      0,
      (DateTime.now().millisecondsSinceEpoch - started) ~/ 1000,
    );
    final time = seconds < 60 ? '${seconds}s' : formatDuration(seconds * 1000);
    return '${compacting ? 'Compacting' : 'Working'} for $time';
  }
}
