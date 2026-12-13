import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:intl/intl.dart';

import '../controls.dart';
import '../format.dart';
import '../rust/api/usage.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'segment_bar.dart';
import 'usage_chart.dart';
import 'usage_limits_view.dart';

const _providerNames = {
  'claude': 'Claude Code',
  'codex': 'Codex',
  'grok': 'Grok',
  'cursor': 'Grok Build',
  'opencode': 'OpenCode',
  'antigravity': 'Antigravity',
  'pi': 'Pi',
  'muse': 'Muse Code',
};

const _windows = [
  (1, 'Past 24h', LogicalKeyboardKey.digit1),
  (7, '7 days', LogicalKeyboardKey.digit2),
  (30, '30 days', LogicalKeyboardKey.digit3),
  (90, '90 days', LogicalKeyboardKey.digit4),
];

const _providerColors = {
  'claude': Color(0xFFD97757),
  'cursor': Color(0xFF8B8B8B),
  'opencode': Color(0xFF5B9BBD),
  'antigravity': Color(0xFF8C7BD1),
  'pi': Color(0xFF4D9F8A),
  'muse': Color(0xFF0866FF),
};

Color providerColor(BuildContext context, String provider) =>
    _providerColors[provider] ??
    (provider == 'grok'
        ? Color.lerp(context.ws.text, context.ws.canvas, 0.28)!
        : context.ws.text);

String providerName(String provider) => _providerNames[provider] ?? provider;

enum _Metric { cost, tokens, limits }

class UsagePage extends StatefulWidget {
  const UsagePage({super.key, required this.state, required this.onClose});

  final SessionState state;
  final VoidCallback onClose;

  @override
  State<UsagePage> createState() => _UsagePageState();
}

class _UsagePageState extends State<UsagePage> {
  _Metric _metric = _Metric.limits;
  int _days = 30;
  final _focus = FocusNode(debugLabel: 'usage page');
  Future<BridgeUsageReport?>? _report;
  late Future<List<BridgeProviderLimits>?> _limits = _readLimits(fresh: false);

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _focus.requestFocus();
    });
  }

  @override
  void dispose() {
    _focus.dispose();
    super.dispose();
  }

  Future<List<BridgeProviderLimits>?> _readLimits({required bool fresh}) {
    final host = widget.state.startHost;
    if (host == null) return Future.value(null);
    return host
        .usageLimits(fresh: fresh)
        .then<List<BridgeProviderLimits>?>(
          (limits) => limits,
          onError: (Object error) {
            widget.state.notify(
              NoticeLevel.error,
              'Could not read limits. $error',
            );
            return null;
          },
        );
  }

  void _refresh() => setState(() {
    if (_metric == _Metric.limits) {
      _limits = _readLimits(fresh: true);
    } else {
      _report = _read();
    }
  });

  Future<BridgeUsageReport?> _read() {
    final host = widget.state.startHost;
    if (host == null) return Future.value(null);
    return host
        .usage(_days)
        .then<BridgeUsageReport?>(
          (report) => report,
          onError: (Object error) {
            widget.state.notify(
              NoticeLevel.error,
              'Could not read usage. $error',
            );
            return null;
          },
        );
  }

  void _chooseWindow(int days) {
    if (days == _days) return;
    setState(() {
      _days = days;
      _report = _read();
    });
  }

  void _chooseMetric(_Metric metric) => setState(() {
    _metric = metric;
    if (metric != _Metric.limits) _report ??= _read();
  });

  String get _windowLabel {
    final now = DateTime.now();
    final format = DateFormat('MMM d');
    if (_days <= 1) {
      final hours = DateFormat('MMM d, HH:mm');
      return '${hours.format(now.subtract(const Duration(days: 1)))} to '
          '${hours.format(now)}';
    }
    final from = DateTime(now.year, now.month, now.day - (_days - 1));
    return '${format.format(from)} to ${format.format(now)}';
  }

  KeyEventResult _key(FocusNode node, KeyEvent event) {
    if (event is! KeyDownEvent) return KeyEventResult.ignored;
    final key = event.logicalKey;
    if (key == LogicalKeyboardKey.keyC) {
      _chooseMetric(_Metric.cost);
      return KeyEventResult.handled;
    }
    if (key == LogicalKeyboardKey.keyT) {
      _chooseMetric(_Metric.tokens);
      return KeyEventResult.handled;
    }
    if (key == LogicalKeyboardKey.keyL) {
      _chooseMetric(_Metric.limits);
      return KeyEventResult.handled;
    }
    final keyboard = HardwareKeyboard.instance;
    if (keyboard.isMetaPressed && keyboard.isShiftPressed) {
      for (final (days, _, digit) in _windows) {
        if (key == digit) {
          _chooseWindow(days);
          return KeyEventResult.handled;
        }
      }
    }
    return KeyEventResult.ignored;
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Focus(
      focusNode: _focus,
      onKeyEvent: _key,
      child: ColoredBox(
        color: ws.canvas,
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Container(
              height: 38,
              padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space4),
              decoration: BoxDecoration(
                border: Border(bottom: BorderSide(color: ws.border)),
              ),
              child: Row(
                children: [
                  Text(
                    'Usage',
                    style: TextStyle(
                      fontWeight: WsMetrics.fwMedium,
                      color: ws.text,
                    ),
                  ),
                  if (_metric != _Metric.limits) ...[
                    const SizedBox(width: WsMetrics.space3),
                    Text(
                      _windowLabel,
                      style: TextStyle(
                        fontSize: WsMetrics.fsSmall,
                        color: ws.textMuted,
                      ),
                    ),
                  ],
                  const Spacer(),
                  LiquidIconButton(
                    icon: LucideIcons.refreshCw,
                    tooltip: _metric == _Metric.limits
                        ? 'Refresh limits'
                        : 'Refresh usage',
                    onPressed: _refresh,
                  ),
                  LiquidIconButton(
                    icon: LucideIcons.x,
                    tooltip: 'Close',
                    onPressed: widget.onClose,
                  ),
                ],
              ),
            ),
            Padding(
              padding: const EdgeInsets.all(WsMetrics.space4),
              child: Wrap(
                spacing: WsMetrics.space2,
                runSpacing: WsMetrics.space2,
                children: [
                  Segments<_Metric>(
                    options: const [
                      (_Metric.cost, 'Cost'),
                      (_Metric.tokens, 'Tokens'),
                      (_Metric.limits, 'Limits'),
                    ],
                    selected: _metric,
                    onSelect: _chooseMetric,
                  ),
                  if (_metric != _Metric.limits)
                    Segments<int>(
                      options: [
                        for (final (days, label, _) in _windows) (days, label),
                      ],
                      selected: _days,
                      onSelect: _chooseWindow,
                    ),
                ],
              ),
            ),
            Expanded(
              child: _metric == _Metric.limits
                  ? FutureBuilder<List<BridgeProviderLimits>?>(
                      future: _limits,
                      builder: (context, snapshot) {
                        if (snapshot.connectionState != ConnectionState.done) {
                          return const _Notice('Loading…');
                        }
                        final limits = snapshot.data;
                        if (limits == null) {
                          return _Notice(
                            widget.state.startHost == null
                                ? 'No agent host to read limits from.'
                                : 'Could not read limits.',
                          );
                        }
                        return UsageLimitsView(providers: limits);
                      },
                    )
                  : FutureBuilder<BridgeUsageReport?>(
                      future: _report,
                      builder: _body,
                    ),
            ),
          ],
        ),
      ),
    );
  }

  Widget _body(
    BuildContext context,
    AsyncSnapshot<BridgeUsageReport?> snapshot,
  ) {
    if (snapshot.connectionState != ConnectionState.done) {
      return const _Notice('Loading…');
    }
    final report = snapshot.data;
    if (report == null) {
      return _Notice(
        widget.state.startHost == null
            ? 'No agent host to read usage from.'
            : 'Could not read usage.',
      );
    }
    final ranked = _ranked(report);
    if (ranked.isEmpty) return const _Notice('No activity in this window.');
    final ws = context.ws;
    final cost = _metric == _Metric.cost;
    final muted = TextStyle(fontSize: WsMetrics.fsSmall, color: ws.textMuted);
    final hourly = _days <= 1;
    final heading = cost
        ? (hourly ? 'Hourly cost' : 'Daily cost')
        : (hourly ? 'Hourly processed tokens' : 'Daily processed tokens');
    final split = report.split;
    final sectionTitle = TextStyle(
      fontSize: WsMetrics.fsCompact,
      fontWeight: WsMetrics.fwMedium,
      color: ws.text,
    );
    return ListView(
      padding: const EdgeInsets.fromLTRB(
        WsMetrics.space4,
        0,
        WsMetrics.space4,
        WsMetrics.space4,
      ),
      children: [
        Text(
          cost ? _usd.format(report.costUsd) : formatTokens(report.totalTokens),
          style: TextStyle(
            fontSize: WsMetrics.fsDisplay,
            fontWeight: WsMetrics.fwSemibold,
            color: ws.text,
          ),
        ),
        Row(
          spacing: WsMetrics.space2,
          children: [
            Text(
              '${plural(report.sessions, 'session')} · API estimate',
              style: muted,
            ),
            if (report.unpricedRecords > 0)
              Tooltip(
                message:
                    'API estimate excludes ${report.unpricedRecords} unpriced '
                    'records.',
                child: Icon(LucideIcons.info, size: 14, color: ws.textMuted),
              ),
          ],
        ),
        if (report.pricingSource case final source?)
          Text(
            report.pricedAtMs == null
                ? 'Prices from $source'
                : 'Prices from $source · ${DateFormat('MMM d').format(DateTime.fromMillisecondsSinceEpoch(report.pricedAtMs!))}',
            style: muted,
          ),
        const SizedBox(height: WsMetrics.space4),
        Text(heading, style: sectionTitle),
        const SizedBox(height: WsMetrics.space2),
        UsageChart(
          heading: heading,
          points: report.points,
          series: [
            for (final provider in ranked)
              (
                provider: provider.provider,
                name: providerName(provider.provider),
                color: providerColor(context, provider.provider),
              ),
          ],
          cost: cost,
          hourly: hourly,
          days: _days,
          format: (value) =>
              cost ? _usd.format(value) : formatTokens(value.round()),
        ),
        for (final provider in ranked)
          _ProviderRow(
            provider: provider,
            metric: _metric,
            share: _share(provider, report),
            color: providerColor(context, provider.provider),
          ),
        const SizedBox(height: WsMetrics.space5),
        Text('Totals', style: sectionTitle),
        for (final (label, value) in [
          ('Processed tokens', formatTokens(report.totalTokens)),
          ('Cached input', formatTokens(split.cached)),
          (
            'Uncached input',
            formatTokens(split.uncached + split.cacheCreation),
          ),
          ('Output', formatTokens(split.output)),
          ('Cache savings', _usd.format(report.cacheSavingsUsd)),
        ])
          Padding(
            padding: const EdgeInsets.only(top: WsMetrics.space1),
            child: Row(
              children: [
                Expanded(child: Text(label, style: muted)),
                Text(value, style: TextStyle(color: ws.text)),
              ],
            ),
          ),
        const SizedBox(height: WsMetrics.space5),
        Text('Breakdown', style: sectionTitle),
        _ModelTable(
          rows: [
            for (final provider in ranked)
              for (final model in provider.models) (provider, model),
          ],
          cost: cost,
          total: _total(report),
        ),
        for (final problem in report.problems)
          Padding(
            padding: const EdgeInsets.only(top: WsMetrics.space2),
            child: Text(problem, style: muted),
          ),
      ],
    );
  }

  List<BridgeUsageProvider> _ranked(BridgeUsageReport report) {
    final active = report.providers
        .where((provider) => provider.totalTokens > 0 || provider.costUsd > 0)
        .toList();
    active.sort((left, right) => _value(right).compareTo(_value(left)));
    return active;
  }

  num _value(BridgeUsageProvider provider) =>
      _metric == _Metric.cost ? provider.costUsd : provider.totalTokens;

  double _total(BridgeUsageReport report) =>
      _metric == _Metric.cost ? report.costUsd : report.totalTokens.toDouble();

  double _share(BridgeUsageProvider provider, BridgeUsageReport report) {
    final total = _total(report);
    return total == 0 ? 0 : _value(provider) / total;
  }
}

final _usd = NumberFormat.currency(symbol: r'$', decimalDigits: 2);

class _ProviderRow extends StatelessWidget {
  const _ProviderRow({
    required this.provider,
    required this.metric,
    required this.share,
    required this.color,
  });

  final BridgeUsageProvider provider;
  final _Metric metric;
  final double share;
  final Color color;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final cost = metric == _Metric.cost;
    final unpriced =
        provider.models.isNotEmpty &&
        provider.models.every((model) => model.unpriced);
    final value = cost
        ? (unpriced ? 'Unpriced' : _usd.format(provider.costUsd))
        : formatTokens(provider.totalTokens);
    final detail = cost
        ? '${formatPercent(share)} of cost · '
              '${formatTokens(provider.totalTokens)} tokens'
        : '${formatPercent(share)} of tokens · '
              '${_usd.format(provider.costUsd)}';
    final permille = (share * 1000).round().clamp(0, 1000);
    final small = TextStyle(fontSize: WsMetrics.fsSmall, color: ws.textMuted);
    return Padding(
      padding: const EdgeInsets.only(top: WsMetrics.space4),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: WsMetrics.space1,
        children: [
          Row(
            spacing: WsMetrics.space2,
            children: [
              Container(
                width: 8,
                height: 8,
                decoration: BoxDecoration(color: color, shape: BoxShape.circle),
              ),
              Text(
                providerName(provider.provider),
                style: TextStyle(
                  fontSize: WsMetrics.fsCompact,
                  fontWeight: WsMetrics.fwMedium,
                  color: ws.text,
                ),
              ),
              Expanded(
                child: Text(plural(provider.sessions, 'session'), style: small),
              ),
              Text(
                value,
                style: TextStyle(
                  fontSize: WsMetrics.fsCompact,
                  fontFeatures: const [FontFeature.tabularFigures()],
                  color: ws.text,
                ),
              ),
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

class _ModelTable extends StatelessWidget {
  const _ModelTable({
    required this.rows,
    required this.cost,
    required this.total,
  });

  final List<(BridgeUsageProvider, BridgeUsageModel)> rows;
  final bool cost;
  final double total;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final head = TextStyle(fontSize: WsMetrics.fsSmall, color: ws.textMuted);
    final cell = TextStyle(
      fontSize: WsMetrics.fsSmall,
      fontFeatures: const [FontFeature.tabularFigures()],
      color: ws.text,
    );
    double value(BridgeUsageModel model) =>
        cost ? model.costUsd : model.totalTokens.toDouble();
    final sorted = [...rows]
      ..sort((a, b) => value(b.$2).compareTo(value(a.$2)));
    Widget row(List<Widget> cells) => Padding(
      padding: const EdgeInsets.only(top: WsMetrics.space1),
      child: Row(
        spacing: WsMetrics.space2,
        children: [
          SizedBox(width: 24, child: cells[0]),
          Expanded(child: cells[1]),
          SizedBox(
            width: 72,
            child: Align(alignment: Alignment.centerRight, child: cells[2]),
          ),
          SizedBox(
            width: 56,
            child: Align(alignment: Alignment.centerRight, child: cells[3]),
          ),
          SizedBox(
            width: 64,
            child: Align(alignment: Alignment.centerRight, child: cells[4]),
          ),
        ],
      ),
    );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        row([
          Text('#', style: head),
          Text('Model', style: head),
          Text('Cost', style: head),
          Text('Share', style: head),
          Text('Tokens', style: head),
        ]),
        for (final (index, (provider, model)) in sorted.indexed)
          row([
            Text('${index + 1}', style: head),
            Row(
              spacing: WsMetrics.space2,
              children: [
                Container(
                  width: 8,
                  height: 8,
                  decoration: BoxDecoration(
                    color: providerColor(context, provider.provider),
                    shape: BoxShape.circle,
                  ),
                ),
                Expanded(
                  child: Text(
                    model.model,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: cell.copyWith(
                      fontFamily: WsMetrics.fontMono.first,
                      fontFamilyFallback: WsMetrics.fontMono,
                    ),
                  ),
                ),
              ],
            ),
            Text(
              model.unpriced ? 'Unpriced' : _usd.format(model.costUsd),
              style: cell,
            ),
            Text(
              formatPercent(total == 0 ? 0 : value(model) / total),
              style: head,
            ),
            Text(formatTokens(model.totalTokens), style: cell),
          ]),
      ],
    );
  }
}

class _Notice extends StatelessWidget {
  const _Notice(this.text);

  final String text;

  @override
  Widget build(BuildContext context) => Center(
    child: Padding(
      padding: const EdgeInsets.all(WsMetrics.space4),
      child: Text(text, style: TextStyle(color: context.ws.textMuted)),
    ),
  );
}
