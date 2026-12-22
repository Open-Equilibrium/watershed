import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart';
import '../rust/api/details.dart';
import '../rust/api/thread.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import 'model_options.dart';
import 'notice_box.dart';
import 'ticking.dart';

class ProviderSubagentBar extends StatelessWidget {
  const ProviderSubagentBar({super.key, required this.state});

  final SessionState state;

  static String _status(BridgeTurn? turn) {
    if (turn == null) return 'Starting';
    final end = switch (turn.status) {
      BridgeTurnStatus.queued ||
      BridgeTurnStatus.running => DateTime.now().millisecondsSinceEpoch,
      BridgeTurnStatus.completed => turn.endedMs,
      BridgeTurnStatus.aborted => null,
    };
    final label = switch (turn.status) {
      BridgeTurnStatus.queued || BridgeTurnStatus.running => 'Working',
      BridgeTurnStatus.completed => 'Completed',
      BridgeTurnStatus.aborted => 'Interrupted',
    };
    final started = turn.startedMs;
    if (started == null || end == null) return label;
    final took = formatWorkingDuration(end - started);
    return turn.status == BridgeTurnStatus.completed
        ? '$label in $took'
        : '$label $took';
  }

  @override
  Widget build(BuildContext context) {
    final thread = state.thread;
    return ListenableBuilder(
      listenable: Listenable.merge([
        thread.turns,
        thread.model,
        thread.providers,
        thread.lineage,
      ]),
      builder: (context, _) {
        final turn = thread.turns.value.lastOrNull;
        final slug = thread.model.value?.model;
        final model = thread.providers.value
            .expand((provider) => provider.models)
            .where((model) => model.id == slug)
            .firstOrNull;
        final parent = state.main != null
            ? null
            : thread.lineage.value?.rows
                  .where(
                    (row) => row.relation == BridgeLineageRelation.parentAgent,
                  )
                  .firstOrNull;
        return NoticeBox(
          icon: LucideIcons.bot,
          title: [?model?.chipName ?? slug, 'Runs on its own'].join(' · '),
          below: Ticking(
            active: turn?.status == BridgeTurnStatus.running,
            builder: (context) => NoticeBox.detail(context, _status(turn)),
          ),
          actions: [
            if (parent != null)
              GhostButton(
                label: 'Open parent',
                onPressed: () => unawaited(thread.openRelated(parent.threadId)),
              ),
          ],
        );
      },
    );
  }
}
