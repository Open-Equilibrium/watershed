import 'package:flutter/material.dart';

import '../controls.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/tokens.g.dart';
import '../told.dart';
import 'notice_box.dart';

class const AgentSwitchNotice({super.key, required final SessionState state})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final SessionState(:agents, :thread) = state;
    return ListenableBuilder(
      listenable: .merge([
        agents.open,
        agents.switchNoticesClosed,
        thread.contextWindow,
        thread.status,
        thread.handoff,
      ]),
      builder: (context, _) {
        final hosted = agents.open.value;
        final used = thread.contextWindow.value;
        final tokens = used?.tokens;
        if (hosted == null ||
            agents.earlier ||
            thread.handoff.value != null ||
            used == null ||
            tokens == null ||
            used.window <= 0 ||
            tokens * 10 < used.window * 7) {
          return const SizedBox.shrink();
        }
        final now =
            tokens * 5 >= used.window * 4 &&
            thread.status.value != RunStatus.idle;
        if (!now && agents.switchNoticesClosed.value.contains(thread.key)) {
          return const SizedBox.shrink();
        }
        final title = now
            ? 'Continuing in a new thread when this turn ends'
            : '${hosted.title} will continue in a new thread soon';
        return Padding(
          padding: const .only(bottom: WsMetrics.space2),
          child: Told(
            title,
            container: true,
            child: NoticeBox(
              icon: LucideIcons.arrowLeftRight,
              title: title,
              description: now
                  ? 'Any tasks created directly in T3 Code stay with this '
                        'thread and may keep running there.'
                  : 'This happens when a turn ends with the context at least '
                        '80% full. Its memory and its Automations managed '
                        'by Liquid come along. Any tasks created directly in '
                        'T3 Code stay with this thread and may keep running '
                        'there.',
              actions: [
                if (!now)
                  LiquidIconButton(
                    icon: LucideIcons.x,
                    tooltip: 'Dismiss notice',
                    onPressed: agents.closeSwitchNotice,
                  ),
              ],
            ),
          ),
        );
      },
    );
  }
}
