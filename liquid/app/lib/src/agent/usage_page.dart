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

enum _Metric { cost, tokens }

class UsagePage extends StatefulWidget {
  const UsagePage({super.key, required this.state, required this.onClose});

  final SessionState state;
  final VoidCallback onClose;

  @override
  State<UsagePage> createState() => _UsagePageState();
}

class _UsagePageState extends State<UsagePage> {
  _Metric _metric = _Metric.cost;
  int _days = 30;
  final _focus = FocusNode(debugLabel: 'usage page');
  late Future<BridgeUsageReport?> _report = _read();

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

  void _chooseMetric(_Metric metric) => setState(() => _metric = metric);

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
                  const Spacer(),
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
                    ],
                    selected: _metric,
                    onSelect: _chooseMetric,
                  ),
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
              child: FutureBuilder<BridgeUsageReport?>(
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
    final colors = [ws.data1, ws.data2, ws.data3];
    return ListView(
      padding: const EdgeInsets.fromLTRB(
        WsMetrics.space4,
        0,
        WsMetrics.space4,
        WsMetrics.space4,
      ),
      children: [
        Padding(
          padding: const EdgeInsets.only(bottom: WsMetrics.space4),
          child: Text(
            _metric == _Metric.cost
                ? _usd.format(report.costUsd)
                : formatTokens(report.totalTokens),
            style: TextStyle(
              fontSize: WsMetrics.fsDisplay,
              fontWeight: WsMetrics.fwSemibold,
              color: ws.text,
            ),
          ),
        ),
        for (final (index, provider) in ranked.indexed)
          _ProviderRow(
            provider: provider,
            metric: _metric,
            total: _total(report),
            share: _share(provider, report),
            color: colors[index % colors.length],
          ),
        for (final problem in report.problems)
          Padding(
            padding: const EdgeInsets.only(top: WsMetrics.space2),
            child: Text(
              problem,
              style: TextStyle(
                fontSize: WsMetrics.fsSmall,
                color: ws.textMuted,
              ),
            ),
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
    required this.total,
    required this.share,
    required this.color,
  });

  final BridgeUsageProvider provider;
  final _Metric metric;
  final double total;
  final double share;
  final Color color;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final name = _providerNames[provider.provider] ?? provider.provider;
    final unpriced =
        provider.costUsd == 0 && provider.models.any((m) => m.unpriced);
    final value = metric == _Metric.cost
        ? (unpriced ? 'Unpriced' : _usd.format(provider.costUsd))
        : formatTokens(provider.totalTokens);
    final permille = (share * 1000).round().clamp(0, 1000);
    return Padding(
      padding: const EdgeInsets.only(top: WsMetrics.space4),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Row(
            spacing: WsMetrics.space2,
            children: [
              Container(
                width: 8,
                height: 8,
                decoration: BoxDecoration(color: color, shape: BoxShape.circle),
              ),
              Expanded(
                child: Text(
                  name,
                  style: TextStyle(
                    fontSize: WsMetrics.fsCompact,
                    fontWeight: WsMetrics.fwMedium,
                    color: ws.text,
                  ),
                ),
              ),
              Text(
                value,
                style: TextStyle(
                  fontSize: WsMetrics.fsCompact,
                  fontFeatures: const [FontFeature.tabularFigures()],
                  color: ws.text,
                ),
              ),
              SizedBox(
                width: 56,
                child: Text(
                  formatPercent(share),
                  textAlign: TextAlign.end,
                  style: TextStyle(
                    fontSize: WsMetrics.fsSmall,
                    fontFeatures: const [FontFeature.tabularFigures()],
                    color: ws.textMuted,
                  ),
                ),
              ),
            ],
          ),
          const SizedBox(height: WsMetrics.space1),
          SegmentBar(
            segments: [
              BarSegment(permille, color),
              BarSegment(1000 - permille, ws.subtle),
            ],
          ),
          for (final model in provider.models)
            Padding(
              padding: const EdgeInsets.only(
                left: WsMetrics.space4,
                top: WsMetrics.space1,
              ),
              child: Row(
                children: [
                  Expanded(
                    child: Text(
                      model.model,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: TextStyle(
                        fontSize: WsMetrics.fsSmall,
                        fontFamily: WsMetrics.fontMono.first,
                        fontFamilyFallback: WsMetrics.fontMono,
                        color: ws.textMuted,
                      ),
                    ),
                  ),
                  Text(
                    metric == _Metric.cost
                        ? (model.unpriced
                              ? 'Unpriced'
                              : _usd.format(model.costUsd))
                        : formatTokens(model.totalTokens),
                    style: TextStyle(
                      fontSize: WsMetrics.fsSmall,
                      fontFeatures: const [FontFeature.tabularFigures()],
                      color: ws.textMuted,
                    ),
                  ),
                ],
              ),
            ),
        ],
      ),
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
