import 'package:flutter/material.dart';

import '../format.dart';
import '../rust/api/details.dart';
import '../rust/api/usage.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'fill_bar.dart';

String paceTip(BridgePace pace) => switch (pace) {
  BridgePace.ahead => 'Ahead of pace: spending faster than the window elapses',
  BridgePace.on_ => 'On pace with the window',
  BridgePace.under => 'Under pace: headroom left for the rest of the window',
};

class UsageLimitsView extends StatelessWidget {
  const UsageLimitsView({super.key, required this.providers});

  final List<BridgeProviderLimits> providers;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    if (providers.isEmpty) {
      return Center(
        child: Text(
          'No provider on this agent host reports subscription limits.',
          style: TextStyle(color: ws.textMuted),
        ),
      );
    }
    return ListView(
      padding: const EdgeInsets.fromLTRB(
        WsMetrics.space4,
        0,
        WsMetrics.space4,
        WsMetrics.space4,
      ),
      children: [
        for (final provider in providers)
          Padding(
            padding: const EdgeInsets.only(bottom: WsMetrics.space5),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              spacing: WsMetrics.space3,
              children: [
                Text(
                  provider.provider,
                  style: TextStyle(
                    fontWeight: WsMetrics.fwSemibold,
                    color: ws.text,
                  ),
                ),
                if (provider.limits.notice case final notice?)
                  Text(notice, style: TextStyle(color: ws.textMuted)),
                for (final window in provider.limits.windows)
                  _WindowRow(window: window),
              ],
            ),
          ),
      ],
    );
  }
}

class _WindowRow extends StatelessWidget {
  const _WindowRow({required this.window});

  final BridgeUsageWindow window;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final left = window.remainingPercent;
    final tone = left <= 10
        ? ws.danger
        : left <= 20
        ? ws.warning
        : ws.text;
    final resetsAt = window.resetsAtMs;
    final windowLeft = window.windowLeftPercent;
    final pace = window.pace;
    final muted = TextStyle(fontSize: WsMetrics.fsSmall, color: ws.textMuted);
    final resets = resetsAt == null
        ? null
        : formatDuration(resetsAt - DateTime.now().millisecondsSinceEpoch);
    return Tooltip(
      message: [
        '$left% left${windowLeft == null ? '' : ' · $windowLeft% of the window left'}',
        if (windowLeft != null) 'The line is where even spending would be.',
        if (resetsAt != null) 'Resets ${formatClockMs(resetsAt)} · in $resets',
      ].join('\n'),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: WsMetrics.space1,
        children: [
          Row(
            spacing: WsMetrics.space2,
            children: [
              Expanded(
                child: Text(window.label, style: TextStyle(color: ws.text)),
              ),
              Text('$left% left', style: TextStyle(color: tone)),
            ],
          ),
          FillBar(
            fraction: left / 100,
            tick: windowLeft == null ? null : windowLeft / 100,
            track: ws.borderStrong,
            fill: tone == ws.text ? ws.textFaint : tone,
            mark: ws.textMuted,
          ),
          Row(
            spacing: WsMetrics.space2,
            children: [
              if (pace != null)
                Tooltip(
                  message: paceTip(pace),
                  child: Text(switch (pace) {
                    BridgePace.ahead => 'Ahead of pace',
                    BridgePace.on_ => 'On pace',
                    BridgePace.under => 'Under pace',
                  }, style: muted),
                ),
              const Spacer(),
              if (resets != null) Text('resets in $resets', style: muted),
            ],
          ),
        ],
      ),
    );
  }
}
