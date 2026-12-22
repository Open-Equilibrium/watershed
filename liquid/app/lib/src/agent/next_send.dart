import 'package:flutter/material.dart';

import '../controls.dart';
import '../rust/api/events.dart';
import '../session/send_intent.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/tokens.g.dart';
import 'notice_box.dart';

class NextSend extends ChangeNotifier {
  NextSend(this.thread) {
    _sources.addListener(notifyListeners);
  }

  final ThreadSession thread;
  late final Listenable _sources = Listenable.merge([
    intent,
    thread.items,
    thread.request,
    thread.secretRequest,
  ]);

  SendIntent get intent => thread.intent;

  bool get _asked =>
      thread.request.value != null || thread.secretRequest.value != null;

  bool get _hasMessages =>
      thread.items.value.any((item) => item.kind == BridgeItemKind.userMessage);

  bool get offersClear => _hasMessages && !_asked;

  bool get _approving =>
      thread.requests.value.any((request) => request.approval != null);

  bool get startsFresh => fresh != null;

  Object? get fresh => _hasMessages && !_approving ? intent.fresh : null;

  @override
  void dispose() {
    _sources.removeListener(notifyListeners);
    super.dispose();
  }
}

class FreshSessionBanner extends StatelessWidget {
  const FreshSessionBanner({super.key, required this.next});

  final NextSend next;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: next,
    builder: (context, _) => next.startsFresh
        ? Padding(
            padding: const EdgeInsets.only(bottom: WsMetrics.space2),
            child: NoticeBox(
              icon: LucideIcons.eraser,
              title: 'Your next message starts a fresh session',
              description:
                  'The agent won’t see earlier messages in this thread.',
              actions: [
                LiquidIconButton(
                  icon: LucideIcons.x,
                  tooltip: 'Keep the current session',
                  onPressed: next.intent.keepSession,
                ),
              ],
            ),
          )
        : const SizedBox.shrink(),
  );
}
