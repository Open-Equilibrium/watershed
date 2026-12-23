import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart';
import '../owned_subtree.dart';
import '../rust/api/usage.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'usage_chart.dart';
import 'usage_format.dart';
import 'usage_merge.dart';
import 'usage_preferences.dart';
import 'usage_providers.dart';
import 'usage_share_bar.dart';

Future<bool> showUsageModel(
  BuildContext context, {
  required ModelUsage model,
  required UsageMetric metric,
  required BridgeUsagePeriod period,
  required MergedUsage usage,
  required double? share,
}) async =>
    await showOwnedDialog<bool>(
      context: context,
      builder: (context) => _ModelDialog(
        model: model,
        metric: metric,
        period: period,
        usage: usage,
        share: share,
      ),
    ) ??
    false;

class const _ModelDialog({
  required final ModelUsage model,
  required final UsageMetric metric,
  required final BridgeUsagePeriod period,
  required final MergedUsage usage,
  required final double? share,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final muted = smallStyle(ws.textMuted);
    final cost = metric == .cost && !model.costUnknown;
    final hourly = period.sinceTime != null;
    final slots = hourly
        ? enumerateHours(period.sinceTime!, period.untilTime ?? '')
        : enumerateDays(period.sinceDay, period.untilDay);
    final unpriced = model.unpricedTokens.round();
    final stats = [
      ('Cost', model.costUnknown ? 'Unpriced' : formatUsd(model.cost)),
      ('Tokens', formatTokens(model.tokens)),
      if (model.costPerMillion case final price?)
        ('Per 1M tokens', formatUsd(price)),
      if (model.cacheHitRate case final rate?)
        ('Cache hit', formatUsageShare(rate)),
    ];
    return Dialog(
      backgroundColor: Colors.transparent,
      elevation: 0,
      child: FloatingPanel(
        constraints: const BoxConstraints(maxWidth: 720),
        padding: const .all(WsMetrics.space5),
        child: Material(
          type: .transparency,
          child: Column(
            mainAxisSize: .min,
            crossAxisAlignment: .stretch,
            spacing: WsMetrics.space3,
            children: [
              Row(
                spacing: WsMetrics.space2,
                children: [
                  Container(
                    width: 8,
                    height: 8,
                    decoration: BoxDecoration(
                      color: providerColor(context, model.provider),
                      shape: .circle,
                    ),
                  ),
                  Expanded(
                    child: Text(
                      model.model,
                      style: Theme.of(context).textTheme.titleSmall
                          ?.copyWith(fontWeight: WsMetrics.fwSemibold),
                    ),
                  ),
                ],
              ),
              Text(
                [
                  providerName(model.provider),
                  if (share case final share?)
                    '${formatUsageShare(share)} of cost',
                ].join(' · '),
                style: muted,
              ),
              Flexible(
                child: SingleChildScrollView(
                  child: Column(
                    crossAxisAlignment: .stretch,
                    spacing: WsMetrics.space5,
                    children: [
                      Wrap(
                        spacing: WsMetrics.space6,
                        runSpacing: WsMetrics.space3,
                        children: [
                          for (final (label, value) in stats)
                            Column(
                              crossAxisAlignment: .start,
                              children: [
                                Text(label, style: muted),
                                Text(
                                  value,
                                  style: TextStyle(
                                    fontSize: WsMetrics.fsDisplay,
                                    fontWeight: WsMetrics.fwSemibold,
                                    color: ws.text,
                                  ),
                                ),
                              ],
                            ),
                        ],
                      ),
                      UsageChart(
                        heading: cost ? 'Cost' : 'Processed tokens',
                        periods: hourly ? usage.hourly : usage.daily,
                        series: [model.provider],
                        cost: cost,
                        hourly: hourly,
                        slots: slots,
                        reference: period.untilTime,
                      ),
                      if (!model.costUnknown)
                        UsageShareBar(
                          label: 'Cost by type',
                          shares: costTypeShares(usage.categoryCost),
                          format: formatUsd,
                        ),
                      UsageShareBar(
                        label: 'Tokens by type',
                        shares: tokenTypeShares(model),
                        format: (value) => formatTokens(value.round()),
                      ),
                      if (usage.speed.fast + usage.speed.ultrafast > 0)
                        UsageShareBar(
                          label: 'Cost by speed',
                          shares: speedShares(usage.speed),
                          format: formatUsd,
                          premium: usage.speed.premium,
                        ),
                    ],
                  ),
                ),
              ),
              Row(
                spacing: WsMetrics.space3,
                children: [
                  Expanded(
                    child: unpriced > 0
                        ? Text(
                            '${formatTokens(unpriced)} '
                            '${unpriced == 1 ? 'token has' : 'tokens have'} '
                            'no known price',
                            style: muted,
                          )
                        : const SizedBox.shrink(),
                  ),
                  if (unpriced > 0)
                    PrimaryButton(
                      focusable: true,
                      label: 'Set price',
                      onPressed: () => Navigator.of(context).pop(true),
                    ),
                  SecondaryButton(
                    focusable: true,
                    label: 'Close',
                    onPressed: () => Navigator.of(context).pop(false),
                  ),
                ],
              ),
            ],
          ),
        ),
      ),
    );
  }
}
