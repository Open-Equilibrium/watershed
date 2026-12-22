import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart';
import '../rust/api/events.dart';
import '../rust/api/timeline.dart';
import '../session/send_intent.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'composer_commands.dart';
import 'notice_box.dart';

class NextSend extends ChangeNotifier {
  NextSend(this.state) {
    _sources.addListener(notifyListeners);
    thread.activity.addListener(_awaitCompaction);
    _awaitCompaction();
  }

  final SessionState state;
  late final ThreadSession thread = state.thread;
  Timer? _cold;
  late final Listenable _sources = Listenable.merge([
    intent,
    thread.items,
    thread.activity,
    thread.status,
    thread.queued,
    thread.sending,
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

  bool get _idle =>
      thread.status.value == RunStatus.idle &&
      thread.queued.value.isEmpty &&
      intent.fresh == null &&
      !_asked;

  int? get coldTokens {
    final first = thread.activity.value.compactFirst;
    return first != null &&
            _idle &&
            state.clock().millisecondsSinceEpoch >= first.fromMs
        ? first.tokens
        : null;
  }

  bool compacts(String typed) =>
      coldTokens != null && !intent.keepHistory && !isCompactCommand(typed);

  BridgePromptSuggestion? get suggestion {
    final offered = thread.activity.value.suggestion;
    return offered != null &&
            _idle &&
            thread.sending.value == 0 &&
            offered.run != intent.dismissedSuggestion
        ? offered
        : null;
  }

  void _awaitCompaction() {
    _cold?.cancel();
    final from = thread.activity.value.compactFirst?.fromMs;
    if (from == null) return;
    final wait = from - state.clock().millisecondsSinceEpoch;
    if (wait > 0) _cold = Timer(Duration(milliseconds: wait), notifyListeners);
  }

  @override
  void dispose() {
    _cold?.cancel();
    thread.activity.removeListener(_awaitCompaction);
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

class CompactToggle extends StatelessWidget {
  const CompactToggle({
    super.key,
    required this.intent,
    required this.tokens,
    required this.narrow,
  });

  final SendIntent intent;
  final int tokens;
  final bool narrow;

  @override
  Widget build(BuildContext context) {
    final count = formatTokens(tokens);
    final keep = intent.keepHistory;
    final tooltip = keep
        ? 'Next send keeps all $count tokens. Click to compact first'
        : 'Next send compacts $count tokens first. Click to keep full history';
    void toggle() => intent.keepHistory = !keep;
    return Semantics(
      container: true,
      button: true,
      toggled: !keep,
      label: 'Compact $count tokens of history before sending',
      onTap: toggle,
      excludeSemantics: true,
      child: narrow
          ? LiquidIconButton(
              icon: LucideIcons.minimize2,
              tooltip: tooltip,
              on: !keep,
              onPressed: toggle,
            )
          : Tooltip(
              message: tooltip,
              child: GhostButton(
                icon: LucideIcons.minimize2,
                label: '${keep ? 'Keep' : 'Compact'} $count',
                focusable: true,
                onPressed: toggle,
              ),
            ),
    );
  }
}

class SuggestionHint extends StatelessWidget {
  const SuggestionHint({super.key, required this.onUse});

  final VoidCallback onUse;

  @override
  Widget build(BuildContext context) => Semantics(
    container: true,
    button: true,
    label: 'Use suggested prompt',
    onTap: onUse,
    excludeSemantics: true,
    child: MouseRegion(
      cursor: SystemMouseCursors.click,
      child: GestureDetector(
        onTap: onUse,
        child: Container(
          padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space2),
          decoration: roundedBox(null, border: context.ws.border),
          child: Text('⇥ Tab', style: smallStyle(context.ws.textMuted)),
        ),
      ),
    ),
  );
}
