import 'package:flutter/material.dart';

import '../diff/diff_settings.dart';
import '../owned_subtree.dart';
import '../session/session_state.dart';
import '../workspace/chat_code.dart';
import 'action_area.dart';
import 'agent_cards.dart';
import 'chat_drop.dart';
import 'chat_settings.dart';
import 'chat_view.dart';

class const BesideChat({
  super.key,
  required final SessionState session,
  required final FocusNode composerFocus,
  required final ValueNotifier<bool> finding,
  required final ValueGetter<bool> shown,
  required final ValueChanged<int> onOpenDiff,
  required final ValueChanged<String> onRun,
  required final ValueChanged<String> onOpenTerminal,
  required final DiffSettingsController diffSettings,
  final Key? inputKey,
  final AgentCards? cards,
  final ChatSettingsController? chatSettings,
  final ValueChanged<String>? openCode,
  final bool Function(String url)? tookLink,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => OwnedSubtree(
    owner: session.current,
    builder: (thread) => ThreadDrop(
      state: session,
      thread: thread,
      child: ListenableBuilder(
        listenable: diffSettings,
        builder: (context, chat) => ChatCodeScope(
          wrap: diffSettings.value.wordWrap,
          onRun: onRun,
          onError: (text) => session.notify(.error, text),
          tookLink: tookLink,
          child: chat!,
        ),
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
          onOpenTerminal: onOpenTerminal,
        ),
      ),
    ),
  );
}
