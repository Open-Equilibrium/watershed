import 'dart:math' as math;

import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart';
import '../rust/api/thread.dart';
import '../rust/third_party/meta_harness_core.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'ticking.dart';

class const TurnFold({
  super.key,
  required final String label,
  required final bool open,
  required final VoidCallback onToggle,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Container(
      margin: const .only(bottom: WsMetrics.space2),
      padding: const .only(top: WsMetrics.space1, bottom: WsMetrics.space2),
      decoration: ruledBox(ws),
      alignment: .centerLeft,
      child: _Disclosure(label: label, open: open, onToggle: onToggle),
    );
  }
}

class const _Disclosure({
  required final String label,
  required final bool open,
  required final VoidCallback onToggle,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final muted = context.ws.textMuted;
    return InkButton(
      expanded: open,
      borderRadius: .circular(WsMetrics.radius),
      onTap: onToggle,
      child: Padding(
        padding: const .symmetric(horizontal: WsMetrics.space1),
        child: Row(
          mainAxisSize: .min,
          spacing: WsMetrics.space1,
          children: [
            Text(
              label,
              style: TextStyle(
                color: muted,
                fontSize: WsMetrics.fsCompact,
                fontFeatures: const [.tabularFigures()],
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
    );
  }
}

class const TurnChanges({
  super.key,
  required final BridgeTurn turn,
  final VoidCallback? onOpenDiff,
  final VoidCallback? onRevert,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final files = turn.files;
    final style = compactStyle(ws.textMuted);
    final changes = [
      Text('$files changed file${files == 1 ? '' : 's'}', style: style),
      Text('+${turn.added}', style: style.copyWith(color: ws.success)),
      Text('−${turn.removed}', style: style.copyWith(color: ws.danger)),
      if (onOpenDiff case final open?)
        GhostButton(label: 'Open diff', onPressed: open),
    ];
    final revert = onRevert == null
        ? null
        : GhostButton(
            label: 'Revert files to before this turn…',
            icon: LucideIcons.undo2,
            onPressed: onRevert!,
          );
    return LayoutBuilder(
      builder: (context, room) {
        final inline = revert != null && room.maxWidth >= 544;
        final summary = Wrap(
          crossAxisAlignment: .center,
          spacing: WsMetrics.space2,
          children: [...changes, if (!inline) ?revert],
        );
        if (!inline) return summary;
        return Row(
          spacing: WsMetrics.space1,
          children: [
            ConstrainedBox(
              constraints: BoxConstraints(maxWidth: room.maxWidth - 120),
              child: summary,
            ),
            Flexible(child: revert),
          ],
        );
      },
    );
  }
}

class const WorkingRow({
  super.key,
  final int? startedMs,
  final String? awaiting,
  final RunPhase? phase,
  final int? agents,
  final bool open = true,
  final VoidCallback? onToggle,
  final Widget? trailing,
}) extends StatelessWidget {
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
    active:
        awaiting == null && phase != .preparingWorktree && startedMs != null,
    builder: (context) {
      final label = awaiting ?? _label();
      final count = agents;
      if (count == null) {
        return Text(label, style: compactStyle(context.ws.textMuted));
      }
      return Align(
        alignment: .centerLeft,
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
    if (phase == .preparingWorktree) {
      return 'Setting up worktree…';
    }
    final compacting = phase == .compacting;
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
