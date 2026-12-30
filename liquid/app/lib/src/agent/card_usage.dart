import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart';
import '../rust/api/details.dart';
import '../rust/api/usage.dart';
import '../rust/third_party/meta_harness_core.dart';
import '../session/session_state.dart';
import '../theme/theme.dart';
import 'card_limits.dart';
import 'fill_bar.dart';
import 'session_card_rows.dart';
import 'session_card_statistics.dart';
import 'usage_access.dart';

class const UsageSection({
  super.key,
  required final SessionState state,
  required final BridgeUsageLimits? limits,
  required final List<CardLimit> rows,
  required final bool divided,
}) extends StatelessWidget {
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
        state.notify(.warning, 'Could not read limits: $error');
      }
      await thread.readUsage();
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

class const _LimitRow(final CardLimit limit) extends StatelessWidget {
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

  static String _paceLabel(Pace pace) => switch (pace) {
    .ahead => 'Ahead of pace',
    .on_ => 'On pace',
    .under => 'Under pace',
  };
}
