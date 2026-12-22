import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart';
import '../rust/api/details.dart';
import '../rust/api/usage.dart';
import '../session/session_state.dart';
import '../theme/theme.dart';
import 'card_limits.dart';
import 'fill_bar.dart';
import 'session_card_rows.dart';
import 'session_card_statistics.dart';
import 'usage_access.dart';
import 'usage_limits.dart';

class UsageSection extends StatelessWidget {
  const UsageSection({
    super.key,
    required this.state,
    required this.limits,
    required this.rows,
    required this.divided,
  });

  final SessionState state;
  final BridgeUsageLimits? limits;
  final List<CardLimit> rows;
  final bool divided;

  void _setUp(BuildContext context) {
    final thread = state.thread;
    final instance = thread.model.value?.instance;
    if (instance == null) return;
    final provider = thread.providers.value
        .where((provider) => provider.instance == instance)
        .firstOrNull;
    final prompt = usageAccessPrompt(
      state,
      thread.address,
      BridgeUsageAccessRequest(
        instance: instance,
        driver: provider?.driver ?? instance,
        name: provider?.name,
      ),
    );
    Future<void> readAgain() async {
      try {
        await state
            .liveHost(prompt.host, prompt.environment)
            .usageLimits(fresh: true);
      } on Object catch (error) {
        state.notify(NoticeLevel.warning, 'Could not read limits: $error');
      }
      await thread.readStatistics();
    }

    unawaited(
      askUsageAccess(
        context,
        state,
        prompt,
        onSaved: () => unawaited(readAgain()),
      ),
    );
  }

  @override
  Widget build(BuildContext context) => CardSection(
    divided: divided,
    children: [
      if (limits?.needsAccess ?? false)
        StatisticsRow(
          label: 'Limits',
          value: GhostButton(label: 'Set up', onPressed: () => _setUp(context)),
        )
      else if (rows.isEmpty)
        StatisticsRow(
          label: 'Limits',
          value: const Text('Unavailable'),
          tip: [?limits?.notice],
        ),
      for (final limit in rows) _LimitRow(limit),
    ],
  );
}

class _LimitRow extends StatelessWidget {
  const _LimitRow(this.limit);

  final CardLimit limit;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final left = limit.remaining;
    final tone = left <= 10
        ? ws.danger
        : left <= 20
        ? ws.warning
        : null;
    final resetsAt = limit.resetsAt;
    final resets = formatUntil(resetsAt);
    final shown = shownUsage(left);
    return StatisticsRow(
      label: switch (limit.account) {
        final account? => '${limit.label} · $account',
        null => limit.label,
      },
      bar: FillBar(
        fraction: shown / 100,
        track: ws.borderStrong,
        fill: tone ?? ws.textFaint,
        mark: ws.textMuted,
      ),
      value: Text(
        '$shown%',
        style: tone == null ? null : TextStyle(color: tone),
      ),
      tip: [
        '${limit.label}: $shown% $shownUsageWord'
            '${limit.accounts > 1 ? ' across ${limit.accounts} accounts' : ''}',
        ?limit.account,
        if (resets != null)
          '${switch (limit.restores) {
            final restores? => '+$restores% in',
            null => 'Resets in',
          }} $resets · ${formatClockMs(resetsAt!)}',
        if (limit.pace case final pace?) _paceLabel(pace),
        if (limit.from.isNotEmpty) 'From ${limit.from.join(', ')}',
      ],
    );
  }

  static String _paceLabel(UsagePace pace) => switch (pace) {
    UsagePace.ahead => 'Ahead of pace',
    UsagePace.on => 'On pace',
    UsagePace.under => 'Under pace',
  };
}
