import 'package:flutter/material.dart';

import '../format.dart';
import '../theme/text_figures.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'segment_bar.dart';
import 'usage_format.dart';
import 'usage_merge.dart';

typedef _Share = ({String label, double value, double ink});

List<_Share> _costTypes(CostByType cost) => [
  (label: 'Input', value: cost.input, ink: 0.6),
  (label: 'Cache read', value: cost.cacheRead, ink: 0.3),
  (label: 'Cache write', value: cost.cacheWrite, ink: 0.72),
  (label: 'Output', value: cost.output, ink: 1),
  (label: 'Other', value: cost.unsplit >= 0.005 ? cost.unsplit : 0, ink: 0.44),
];

List<_Share> _tokenTypes(UsageTally tally) => [
  (label: 'Input', value: tally.uncached.toDouble(), ink: 0.6),
  (label: 'Cache read', value: tally.cached.toDouble(), ink: 0.3),
  (label: 'Cache write', value: tally.cacheCreation.toDouble(), ink: 0.72),
  (label: 'Thinking', value: tally.thinking.toDouble(), ink: 0.44),
  (
    label: tally.thinking > 0 ? 'Other output' : 'Output',
    value: (tally.output - tally.thinking).toDouble(),
    ink: 1,
  ),
];

List<_Share> _speeds(CostBySpeed speed) => [
  (label: 'Standard', value: speed.standard, ink: 0.34),
  (label: 'Fast', value: speed.fast, ink: 0.66),
  (label: 'Ultrafast', value: speed.ultrafast, ink: 1),
];

class const UsageShareBar._({
  required final String label,
  required final List<_Share> shares,
  required final String Function(double value) format,
  final double? premium,
}) extends StatelessWidget {
  UsageShareBar.costTypes(CostByType cost)
    : this._(
        label: 'Cost by type',
        shares: _costTypes(cost),
        format: formatUsd,
      );

  UsageShareBar.speeds(CostBySpeed speed)
    : this._(
        label: 'Cost by speed',
        shares: _speeds(speed),
        format: formatUsd,
        premium: speed.premium,
      );

  UsageShareBar.tokenTypes(UsageTally tally)
    : this._(
        label: 'Tokens by type',
        shares: _tokenTypes(tally),
        format: (value) => formatTokens(value.round()),
      );

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final shown = [
      for (final share in shares)
        if (share.value > 0) share,
    ];
    final total = shown.fold(0.0, (sum, share) => sum + share.value);
    Color color(_Share share) => Color.lerp(ws.card, ws.text, share.ink)!;
    final muted = smallStyle(ws.textMuted);
    return Column(
      crossAxisAlignment: .stretch,
      spacing: WsMetrics.space2,
      children: [
        Row(
          children: [
            Expanded(
              child: Text(
                label,
                style: compactStyle(ws.text, WsMetrics.fwMedium),
              ),
            ),
            if (premium case final premium?)
              Text('Premium ${formatUsd(premium)}', style: muted),
          ],
        ),
        SegmentBar(
          height: 8,
          segments: [
            for (final share in shown)
              BarSegment(
                total == 0 ? 0 : (share.value / total * 1000).round(),
                color(share),
              ),
          ],
        ),
        Wrap(
          spacing: WsMetrics.space4,
          runSpacing: WsMetrics.space1,
          children: [
            for (final share in shown)
              Tooltip(
                message:
                    '${share.label} · ${format(share.value)} · '
                    '${formatUsageShare(share.value / total)}',
                child: Row(
                  mainAxisSize: .min,
                  spacing: WsMetrics.space2,
                  children: [
                    Container(
                      width: 8,
                      height: 8,
                      decoration: BoxDecoration(
                        color: color(share),
                        shape: .circle,
                      ),
                    ),
                    Text(share.label, style: muted),
                    Text(
                      format(share.value),
                      style: smallStyle(ws.text).tabular,
                    ),
                  ],
                ),
              ),
          ],
        ),
      ],
    );
  }
}
