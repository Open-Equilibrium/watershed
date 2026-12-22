import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/tokens.g.dart';
import 'model_picker.dart' show modelOf;
import 'notice_box.dart';

class ModelStandInNotice extends StatelessWidget {
  const ModelStandInNotice({super.key, required this.state});

  final SessionState state;

  @override
  Widget build(BuildContext context) {
    final thread = state.thread;
    return ListenableBuilder(
      listenable: Listenable.merge([
        thread.fallback,
        thread.model,
        thread.providers,
      ]),
      builder: (context, _) {
        final standIn = thread.fallback.value;
        final using = thread.model.value;
        if (!thread.draft || standIn == null || using == null) {
          return const SizedBox.shrink();
        }
        final providers = thread.providers.value;
        final wanted = standIn.wanted;
        final resets = switch (standIn.resetsMs) {
          final ms? =>
            ' · resets ${formatDayAware(DateTime.fromMillisecondsSinceEpoch(ms), state.clock())}',
          null => '',
        };
        return Padding(
          padding: const EdgeInsets.only(bottom: WsMetrics.space2),
          child: NoticeBox(
            icon: LucideIcons.clock,
            title: 'Using ${modelOf(providers, using)?.name ?? using.model}',
            description: '${standIn.provider} is out of usage$resets',
            actions: [
              GhostButton(
                label:
                    'Use ${modelOf(providers, wanted)?.name ?? wanted.model}',
                onPressed: () => unawaited(thread.setModel(wanted)),
              ),
              LiquidIconButton(
                icon: LucideIcons.x,
                tooltip: 'Dismiss fallback model notice',
                onPressed: () => thread.fallback.value = null,
              ),
            ],
          ),
        );
      },
    );
  }
}
