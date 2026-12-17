import 'package:flutter/material.dart';

import '../format.dart';
import '../rust/api/thread.dart';
import '../session/session_state.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/row_menu.dart';
import 'fill_bar.dart';
import 'statistics_chart.dart';

const _valueWidth = 110.0;

class StatisticsRow extends StatefulWidget {
  const StatisticsRow({
    super.key,
    required this.label,
    required this.value,
    this.bar,
    this.tip,
  });

  final String label;
  final Widget value;

  final Widget? bar;

  final List<String>? tip;

  @override
  State<StatisticsRow> createState() => _StatisticsRowState();
}

class _StatisticsRowState extends State<StatisticsRow> {
  bool _hovered = false;
  bool _focused = false;
  final _tip = GlobalKey<TooltipState>();

  void _focusChanged(bool focused) {
    if (!mounted) return;
    setState(() => _focused = focused);
    if (focused) {
      _tip.currentState?.ensureTooltipVisible();
    } else {
      Tooltip.dismissAllToolTips();
    }
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final small = TextStyle(
      fontSize: WsMetrics.fsSmall,
      fontWeight: WsMetrics.fwRegular,
      color: ws.text,
    );
    final value = DefaultTextStyle.merge(
      maxLines: 1,
      overflow: TextOverflow.ellipsis,
      softWrap: false,
      style: small.copyWith(
        fontWeight: WsMetrics.fwMedium,
        color: ws.text,
        fontFeatures: const [FontFeature.tabularFigures()],
      ),
      child: widget.value,
    );
    final tip = widget.tip;
    final row = HoverRegion(
      onHover: (hovered, _) {
        if (mounted) setState(() => _hovered = hovered);
      },
      child: Container(
        height: 24,
        padding: const EdgeInsets.symmetric(horizontal: 10),
        decoration: BoxDecoration(
          color: (_hovered || _focused) && tip != null ? ws.hover : null,
          borderRadius: BorderRadius.circular(WsMetrics.radiusMd),
        ),
        child: Row(
          spacing: 10,
          children: [
            SizedBox(
              width: 96,
              child: Text(
                widget.label,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: small.copyWith(color: ws.textFaint),
              ),
            ),
            if (widget.bar case final bar?)
              Expanded(child: bar)
            else
              const Spacer(),
            SizedBox(
              width: _valueWidth,
              child: Align(alignment: Alignment.centerRight, child: value),
            ),
          ],
        ),
      ),
    );
    if (tip == null) return row;
    return Focus(
      onFocusChange: _focusChanged,
      child: Tooltip(
        key: _tip,
        richMessage: _tipSpan(ws, tip),
        decoration: statisticsTipDecoration(ws),
        padding: statisticsTipPadding,
        child: row,
      ),
    );
  }

  static InlineSpan _tipSpan(WsPalette ws, List<String> lines) {
    final style = statisticsTipStyle(ws).copyWith(height: 1.4);
    return TextSpan(
      style: style,
      children: [
        for (final (index, line) in lines.indexed)
          TextSpan(
            text: index == lines.length - 1 ? line : '$line\n',
            style: index == 0
                ? style.copyWith(fontWeight: WsMetrics.fwSemibold)
                : style.copyWith(color: ws.canvas.withValues(alpha: 0.72)),
          ),
      ],
    );
  }
}

class ContextRow extends StatelessWidget {
  const ContextRow({super.key, required this.window});

  final BridgeContext window;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final used = window.tokens;
    final limit = window.window;
    final compacts = window.compactsAt;
    final share = used == null || limit == 0 ? null : used / limit;
    final tone = share == null
        ? null
        : share >= 0.9
        ? ws.danger
        : share >= 0.8
        ? ws.warning
        : null;
    return StatisticsRow(
      label: 'Context',
      bar: FillBar(
        fraction: share,
        tick: compacts == null || limit == 0 ? null : compacts / limit,
        track: ws.borderStrong,
        fill: tone ?? ws.textFaint,
        mark: ws.textMuted,
      ),
      value: Text(
        used == null ? '—' : '${formatTokens(used)} / ${formatTokens(limit)}',
        style: tone == null ? null : TextStyle(color: tone),
      ),
      tip: [
        if (used == null) ...[
          'Context',
          'Not known right after a compaction',
        ] else ...[
          'Context: ${formatShare(used, limit)} used',
          '${formatTokens(used)} of ${formatTokens(limit)} tokens',
        ],
        if (compacts != null)
          'Compacts automatically at about ${formatTokens(compacts)} tokens.',
      ],
    );
  }
}

bool turnRuns(SessionState state) => state.thread.turns.value.any(
  (turn) => turn.status == BridgeTurnStatus.running,
);
