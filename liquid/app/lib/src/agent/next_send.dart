import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../format.dart';
import '../rust/third_party/meta_harness_core.dart';
import '../session/send_intent.dart';
import '../session/session_state.dart';
import '../shortcuts/keymap.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'composer_commands.dart';
import 'notice_box.dart';

class NextSend(final SessionState state) extends ChangeNotifier {
  this {
    _sources.addListener(notifyListeners);
    thread.activity.addListener(_awaitCompaction);
    _awaitCompaction();
  }

  late final ThreadSession thread = state.thread;
  Timer? _cold;
  late final Listenable _sources = .merge([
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

  bool get offersClear => thread.hasMessages && !_asked;

  bool get _approving =>
      thread.requests.value.any((request) => request.approval != null);

  bool get startsFresh => intent.fresh && thread.hasMessages && !_approving;

  bool get _idle =>
      thread.status.value == RunStatus.idle &&
      thread.queued.value.isEmpty &&
      thread.sending.value == 0 &&
      !intent.fresh &&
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

  PromptSuggestion? get suggestion {
    final offered = thread.activity.value.suggestion;
    return offered != null && _idle && offered.run != intent.dismissedSuggestion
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

class const FreshSessionBanner({super.key, required final NextSend next})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: next,
    builder: (context, _) => next.startsFresh
        ? Padding(
            padding: const .only(bottom: WsMetrics.space2),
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

class const CompactToggle({
  super.key,
  required final SendIntent intent,
  required final int tokens,
  required final bool narrow,
}) extends StatelessWidget {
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

class const SuggestionHint({super.key, required final VoidCallback onUse})
    extends StatelessWidget {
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
          padding: const .symmetric(horizontal: WsMetrics.space2),
          decoration: roundedBox(null, border: context.ws.border),
          child: Text(
            controlLeads ? 'Tab' : '⇥ Tab',
            style: smallStyle(context.ws.textMuted),
          ),
        ),
      ),
    ),
  );
}
