import 'package:flutter/material.dart';

import '../controls.dart';
import '../copied.dart';
import '../format.dart';
import '../owned_subtree.dart';
import '../rust/third_party/meta_harness_core.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'usage_chart.dart';
import 'usage_format.dart';
import 'usage_merge.dart';
import 'usage_preferences.dart';
import 'usage_providers.dart';
import 'usage_share_bar.dart';

Future<void> showUsageModel(
  BuildContext context, {
  required ModelUsage model,
  required UsageMetric metric,
  required UsagePeriod period,
  required MergedUsage usage,
  required double? share,
}) => showOwnedDialog<void>(
  context: context,
  builder: (context) => _ModelDialog(
    model: model,
    metric: metric,
    period: period,
    usage: usage,
    share: share,
  ),
);

final _plainName = RegExp(r'^[\w.:/][\w.:/-]*$');
final _quotableName = RegExp(r'^[\w.:/][\w.:/@+=,()\[\] -]*$');

String _priceCommand(String model) {
  final named = _plainName.hasMatch(model)
      ? model
      : _quotableName.hasMatch(model)
      ? "'$model'"
      : 'MODEL';
  return 'meta price set $named --input USD --output USD';
}

class const _ModelDialog({
  required final ModelUsage model,
  required final UsageMetric metric,
  required final UsagePeriod period,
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
                  ColourDot(providerColor(context, model.provider)),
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
                        UsageShareBar.costTypes(usage.categoryCost),
                      UsageShareBar.tokenTypes(model),
                      if (usage.speed.fast + usage.speed.ultrafast > 0)
                        UsageShareBar.speeds(usage.speed),
                    ],
                  ),
                ),
              ),
              if (unpriced > 0) ...[
                Text(
                  'The cost of ${formatTokens(unpriced)} '
                  '${unpriced == 1 ? 'token' : 'tokens'} is unknown. To set a '
                  'price, run this on each agent host that uses this model:',
                  style: muted,
                ),
                CommandLine(_priceCommand(model.model)),
              ],
              Align(
                alignment: .centerRight,
                child: SecondaryButton(
                  focusable: true,
                  label: 'Close',
                  onPressed: () => Navigator.of(context).pop(),
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}
