import 'package:flutter/material.dart';

import '../owned_subtree.dart';
import '../session/session_state.dart';
import 'action_area.dart';
import 'agent_cards.dart';
import 'chat_drop.dart';
import 'chat_settings.dart';
import 'chat_view.dart';

class BesideChat extends StatelessWidget {
  const BesideChat({
    super.key,
    required this.session,
    required this.composerFocus,
    required this.finding,
    required this.shown,
    required this.onOpenDiff,
    this.inputKey,
    this.cards,
    this.chatSettings,
    this.openCode,
  });

  final SessionState session;
  final FocusNode composerFocus;
  final ValueNotifier<bool> finding;
  final ValueGetter<bool> shown;
  final ValueChanged<int> onOpenDiff;
  final Key? inputKey;
  final AgentCards? cards;
  final ChatSettingsController? chatSettings;
  final ValueChanged<String>? openCode;

  @override
  Widget build(BuildContext context) => OwnedSubtree(
    owner: session.current,
    builder: (thread) => ThreadDrop(
      state: session,
      thread: thread,
      child: ChatView(
        state: session,
        input: KeyedSubtree(
          key: inputKey,
          child: ListenableBuilder(
            listenable: session.composerDrafts,
            builder: (context, _) => ActionArea(
              state: session,
              composer: session.composerDrafts.composer,
              composerFocus: composerFocus,
              chatSettings: chatSettings,
              shown: shown,
            ),
          ),
        ),
        cards: cards,
        finding: finding,
        chatSettings: chatSettings,
        openCode: openCode,
        onOpenDiff: onOpenDiff,
      ),
    ),
  );
}
