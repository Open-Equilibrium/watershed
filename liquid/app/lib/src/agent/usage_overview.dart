import 'dart:math' as math;

import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart';
import '../rust/api/usage.dart';
import '../theme/icons.dart';
import '../theme/text_figures.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import '../workspace/section/section_links.dart';
import 'segment_bar.dart';
import 'usage_chart.dart';
import 'usage_format.dart';
import 'usage_merge.dart';
import 'usage_preferences.dart';
import 'usage_providers.dart';
import 'usage_share_bar.dart';

const chatgptUsageUrl = 'https://chatgpt.com/#settings/Usage';

class UsageOverview extends StatefulWidget {
  const UsageOverview({
    super.key,
    required this.merged,
    required this.period,
    required this.metric,
    required this.dimmed,
    required this.sourceMessages,
    required this.pricing,
    required this.chatgptSharing,
    required this.onModel,
  });

  final MergedUsage merged;
  final BridgeUsagePeriod period;
  final UsageMetric metric;
  final bool dimmed;
  final List<String> sourceMessages;
  final BridgeUsageSummary? pricing;
  final bool chatgptSharing;
  final ValueChanged<ModelUsage> onModel;

  @override
  State<UsageOverview> createState() => _UsageOverviewState();
}

class _UsageOverviewState extends State<UsageOverview> {
  var _byTime = false;

  MergedUsage get _merged => widget.merged;

  bool get _cost => widget.metric == UsageMetric.cost;

  bool get _hourly => widget.period.sinceTime != null;

  double _value(UsageTally tally) =>
      _cost ? tally.cost : tally.tokens.toDouble();

  List<ProviderUsage> get _ranked => [
    for (final provider in usageProviders.keys)
      ..._merged.providers.where(
        (entry) =>
            entry.provider == provider && (entry.tokens > 0 || entry.cost > 0),
      ),
  ]..sort((a, b) => _value(b).compareTo(_value(a)));

  Widget _figures(Widget child) =>
      widget.dimmed ? Opacity(opacity: 0.4, child: child) : child;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final muted = smallStyle(ws.textMuted);
    final sectionTitle = compactStyle(ws.text, WsMetrics.fwMedium);
    final ranked = _ranked;
    final hours = switch ((widget.period.sinceTime, widget.period.untilTime)) {
      (final since?, final until?) => enumerateHours(since, until),
      _ => const <String>[],
    };
    final heading = _hourly
        ? (_cost ? 'Hourly cost' : 'Hourly processed tokens')
        : (_cost ? 'Daily cost' : 'Daily processed tokens');
    return ListView(
      padding: const EdgeInsets.fromLTRB(
        WsMetrics.space4,
        0,
        WsMetrics.space4,
        WsMetrics.space4,
      ),
      children: [
        for (final message in widget.sourceMessages)
          Padding(
            padding: const EdgeInsets.only(bottom: WsMetrics.space3),
            child: Text(message, style: muted),
          ),
        _figures(
          Text(
            _cost ? formatUsd(_merged.cost) : formatTokens(_merged.tokens),
            style: TextStyle(
              fontSize: WsMetrics.fsDisplay,
              fontWeight: WsMetrics.fwSemibold,
              color: ws.text,
            ),
          ),
        ),
        Row(
          spacing: WsMetrics.space2,
          children: [
            Flexible(
              child: Text(
                '${plural(_merged.sessions, 'session')}'
                '${_cost ? ' · API estimate' : ''}',
                style: muted,
              ),
            ),
            if (_cost && _merged.unpricedShare > 0)
              Tooltip(
                message:
                    'API estimate excludes '
                    '${formatUsageShare(_merged.unpricedShare)} unpriced '
                    'records.',
                child: Icon(LucideIcons.info, size: 14, color: ws.textMuted),
              ),
          ],
        ),
        if (widget.pricing case final pricing?)
          Text(
            pricing.pricedAtMs == null
                ? 'Prices from ${pricing.pricingSource}'
                : 'Prices from ${pricing.pricingSource} · '
                      '${formatDayShort(DateTime.fromMillisecondsSinceEpoch(pricing.pricedAtMs!).toIso8601String())}',
            style: muted,
          ),
        if (widget.chatgptSharing)
          Row(
            children: [
              Expanded(child: Text('ChatGPT shared usage', style: muted)),
              GhostButton(
                focusable: true,
                label: 'Manage usage',
                icon: LucideIcons.externalLink,
                onPressed: () => Links.browse(chatgptUsageUrl),
              ),
            ],
          ),
        for (final provider in ranked)
          _figures(
            _ProviderRow(
              provider: provider,
              cost: _cost,
              share: _cost
                  ? _merged.costShare(provider)
                  : _merged.tokenShare(provider),
            ),
          ),
        const SizedBox(height: WsMetrics.space4),
        Text(heading, style: sectionTitle),
        const SizedBox(height: WsMetrics.space2),
        UsageChart(
          heading: heading,
          periods: _hourly ? _merged.hourly : _merged.daily,
          series: [for (final provider in ranked) provider.provider],
          cost: _cost,
          hourly: _hourly,
          slots: _hourly
              ? hours
              : enumerateDays(widget.period.sinceDay, widget.period.untilDay),
          reference: widget.period.untilTime,
        ),
        const SizedBox(height: WsMetrics.space5),
        Text('Totals', style: sectionTitle),
        const SizedBox(height: WsMetrics.space2),
        _figures(
          Wrap(
            spacing: WsMetrics.space6,
            runSpacing: WsMetrics.space3,
            children: [
              for (final (label, value) in [
                ('Processed tokens', formatTokens(_merged.tokens)),
                ('Cached input', formatTokens(_merged.cached)),
                ('Uncached input', formatTokens(_merged.uncached)),
                ('Output', formatTokens(_merged.output)),
                ('Cache savings', formatUsd(_merged.cacheSavings)),
              ])
                SizedBox(
                  width: 120,
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(label, style: muted),
                      Text(value, style: TextStyle(color: ws.text).tabular),
                    ],
                  ),
                ),
            ],
          ),
        ),
        if (_merged.tokens > 0) ..._shares(),
        const SizedBox(height: WsMetrics.space5),
        Row(
          children: [
            Expanded(child: Text('Breakdown', style: sectionTitle)),
            Segments<bool>(
              dense: true,
              options: [(false, 'Model'), (true, _hourly ? 'Hour' : 'Day')],
              selected: _byTime,
              onSelect: (byTime) => setState(() => _byTime = byTime),
            ),
          ],
        ),
        if (_byTime)
          _timeTable(context, ranked, hours)
        else
          _modelTable(context),
      ],
    );
  }

  List<Widget> _shares() => [
    const SizedBox(height: WsMetrics.space5),
    if (_cost) ...[
      _figures(
        UsageShareBar(
          label: 'Cost by type',
          shares: costTypeShares(_merged.categoryCost),
          format: formatUsd,
        ),
      ),
      if (_merged.speed.fast + _merged.speed.ultrafast > 0) ...[
        const SizedBox(height: WsMetrics.space5),
        _figures(
          UsageShareBar(
            label: 'Cost by speed',
            shares: speedShares(_merged.speed),
            format: formatUsd,
            premium: _merged.speed.premium,
          ),
        ),
      ],
    ] else
      _figures(
        UsageShareBar(
          label: 'Tokens by type',
          shares: tokenTypeShares(_merged),
          format: (value) => formatTokens(value.round()),
        ),
      ),
  ];

  Widget _cells(List<Widget> cells, List<double?> widths) => Padding(
    padding: const EdgeInsets.symmetric(vertical: WsMetrics.space1),
    child: Row(
      spacing: WsMetrics.space2,
      children: [
        for (final (index, cell) in cells.indexed)
          switch (widths[index]) {
            final width? => SizedBox(
              width: width,
              child: Align(
                alignment: index == 0
                    ? Alignment.centerLeft
                    : Alignment.centerRight,
                child: cell,
              ),
            ),
            null => Expanded(child: cell),
          },
      ],
    ),
  );

  Widget _modelTable(BuildContext context) {
    final ws = context.ws;
    final head = smallStyle(ws.textMuted);
    final cell = smallStyle(ws.text).tabular;
    final models = [..._merged.models];
    if (!_cost) {
      models.sort((a, b) {
        final more = b.tokens.compareTo(a.tokens);
        return more != 0 ? more : b.cost.compareTo(a.cost);
      });
    }
    final peak = models.fold(
      0.0,
      (most, model) => math.max(most, _value(model)),
    );
    const widths = <double?>[24, null, 72, 56, 64];
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        _cells([
          Text('#', style: head),
          Text('Model', style: head),
          Text('Cost', style: head),
          Text('Share', style: head),
          Text('Tokens', style: head),
        ], widths),
        if (models.isEmpty)
          Padding(
            padding: const EdgeInsets.all(WsMetrics.space4),
            child: Text(
              'No activity in this window.',
              textAlign: TextAlign.center,
              style: head,
            ),
          ),
        for (final (index, model) in models.indexed)
          Semantics(
            button: true,
            child: InkWell(
              onTap: () => widget.onModel(model),
              child: _figures(
                _cells([
                  Text('${index + 1}', style: head),
                  Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    spacing: WsMetrics.space1,
                    children: [
                      Row(
                        spacing: WsMetrics.space2,
                        children: [
                          _Dot(providerColor(context, model.provider)),
                          Expanded(
                            child: Text(
                              model.model,
                              maxLines: 1,
                              overflow: TextOverflow.ellipsis,
                              style: cell.mono,
                            ),
                          ),
                        ],
                      ),
                      if (peak > 0 && _value(model) > 0)
                        FractionallySizedBox(
                          widthFactor: math.max(0.03, _value(model) / peak),
                          child: SegmentBar(
                            height: 2,
                            segments: [
                              BarSegment(
                                1,
                                providerColor(context, model.provider),
                              ),
                            ],
                          ),
                        ),
                    ],
                  ),
                  Text(
                    model.costUnknown ? 'Unpriced' : formatUsd(model.cost),
                    style: cell,
                  ),
                  Text(
                    _cost
                        ? model.costUnknown
                              ? ''
                              : formatUsageShare(_merged.costShare(model))
                        : formatUsageShare(_merged.tokenShare(model)),
                    style: head,
                  ),
                  Text(formatTokens(model.tokens), style: cell),
                ], widths),
              ),
            ),
          ),
      ],
    );
  }

  Widget _timeTable(
    BuildContext context,
    List<ProviderUsage> ranked,
    List<String> hours,
  ) {
    final ws = context.ws;
    final head = smallStyle(ws.textMuted);
    final cell = smallStyle(ws.text).tabular;
    final providers = [
      for (final provider in usageProviders.keys)
        if (ranked.any((entry) => entry.provider == provider)) provider,
    ];
    final periods = (_hourly ? _merged.hourly : _merged.daily).reversed;
    final widths = <double?>[null, for (final _ in providers) 80, 72, 64];
    return LayoutBuilder(
      builder: (context, box) {
        final needed = 120.0 + providers.length * 88 + 72 + 64 + 16;
        return SingleChildScrollView(
          scrollDirection: Axis.horizontal,
          child: SizedBox(
            width: math.max(needed, box.maxWidth),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                _cells([
                  Text(_hourly ? 'Hour' : 'Day', style: head),
                  for (final provider in providers)
                    Text(
                      providerName(provider),
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: head,
                    ),
                  Text('Total', style: head),
                  Text('Tokens', style: head),
                ], widths),
                if (periods.isEmpty)
                  Padding(
                    padding: const EdgeInsets.all(WsMetrics.space4),
                    child: Text(
                      'No activity in this window.',
                      textAlign: TextAlign.center,
                      style: head,
                    ),
                  ),
                for (final period in periods)
                  _figures(
                    _cells([
                      Text(
                        period.hourStart == null
                            ? formatDayShort(period.day)
                            : breakdownHourLabel(period.hourStart!, hours),
                        style: cell,
                      ),
                      for (final provider in providers)
                        Text(
                          formatUsd(period.byProvider[provider]?.cost ?? 0),
                          style: head.tabular,
                        ),
                      Text(formatUsd(period.cost), style: cell),
                      Text(formatTokens(period.tokens), style: cell),
                    ], widths),
                  ),
              ],
            ),
          ),
        );
      },
    );
  }
}

class _Dot extends StatelessWidget {
  const _Dot(this.color);

  final Color color;

  @override
  Widget build(BuildContext context) => Container(
    width: 8,
    height: 8,
    decoration: BoxDecoration(color: color, shape: BoxShape.circle),
  );
}

class _ProviderRow extends StatelessWidget {
  const _ProviderRow({
    required this.provider,
    required this.cost,
    required this.share,
  });

  final ProviderUsage provider;
  final bool cost;
  final double share;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final color = providerColor(context, provider.provider);
    final value = cost
        ? formatUsd(provider.cost)
        : formatTokens(provider.tokens);
    final detail = cost
        ? '${formatUsageShare(share)} of cost · '
              '${formatTokens(provider.tokens)} '
              '${provider.tokens == 1 ? 'token' : 'tokens'}'
        : '${formatUsageShare(share)} of tokens · '
              '${formatUsd(provider.cost)}';
    final permille = (share * 1000).round().clamp(0, 1000);
    final small = smallStyle(ws.textMuted);
    return Padding(
      padding: const EdgeInsets.only(top: WsMetrics.space4),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: WsMetrics.space1,
        children: [
          Row(
            spacing: WsMetrics.space2,
            children: [
              _Dot(color),
              Text(
                providerName(provider.provider),
                style: compactStyle(ws.text, WsMetrics.fwMedium),
              ),
              Expanded(
                child: Text(plural(provider.sessions, 'session'), style: small),
              ),
              Text(value, style: compactStyle(ws.text).tabular),
            ],
          ),
          Text(detail, style: small),
          SegmentBar(
            segments: [
              BarSegment(permille, color),
              BarSegment(1000 - permille, ws.subtle),
            ],
          ),
        ],
      ),
    );
  }
}
