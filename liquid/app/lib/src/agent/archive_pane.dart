import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart';
import '../session/projects.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'session_menus.dart';

/// Settings › Archive: the threads archived on every agent host, out of the thread list until restored.
class ArchivedThreadsPane extends StatelessWidget {
  const ArchivedThreadsPane({super.key, required this.state});

  final SessionState state;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: state.recent,
    builder: (context, _) {
      final ws = context.ws;
      final archived = [
        for (final listed in state.recent.value)
          if (listed.thread.archived) listed,
      ];
      if (archived.isEmpty) {
        return Center(
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              Text('No archived threads', style: TextStyle(color: ws.text)),
              const SizedBox(height: WsMetrics.space2),
              Text(
                'Archived threads will appear here.',
                style: TextStyle(color: ws.textMuted),
              ),
            ],
          ),
        );
      }
      return ListView(
        padding: const EdgeInsets.all(WsMetrics.space4),
        children: [
          for (final listed in archived)
            Padding(
              padding: const EdgeInsets.symmetric(vertical: WsMetrics.space2),
              child: Row(
                children: [
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Text(
                          listed.thread.title,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                        ),
                        Text(
                          [
                            state.hostNameOf(listed.address),
                            if (!state.isNoProject(listed))
                              projectName(listed.root),
                            if (listed.thread.updatedMs case final updated?)
                              'Updated ${formatAgo(updated, DateTime.now())}',
                          ].join(' · '),
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: TextStyle(
                            color: ws.textMuted,
                            fontSize: WsMetrics.fsSmall,
                          ),
                        ),
                      ],
                    ),
                  ),
                  SecondaryButton(
                    label: 'Unarchive',
                    onPressed: () => unawaited(
                      state.archive(
                        listed.thread.id,
                        address: listed.address,
                        root: listed.root,
                        archived: false,
                      ),
                    ),
                  ),
                  const SizedBox(width: WsMetrics.space2),
                  LiquidIconButton(
                    icon: LucideIcons.trash,
                    tooltip: 'Delete',
                    semanticsLabel: 'Delete ${listed.thread.title}',
                    onPressed: () =>
                        unawaited(confirmDeleteSession(context, state, listed)),
                  ),
                ],
              ),
            ),
        ],
      );
    },
  );
}
