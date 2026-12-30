import 'dart:async';

import 'package:flutter/material.dart';

import '../after_build.dart';
import '../controls.dart';
import '../listening.dart';
import '../rust/api/events.dart';
import '../session/session_state.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'agent_switch_notice.dart';
import 'chat_settings.dart';
import 'composer.dart';
import 'handoff_dialog.dart';
import 'handoff_notice.dart';
import 'model_stand_in_notice.dart';
import 'provider_subagent_bar.dart';
import 'question_card.dart';
import 'reply_chip.dart';
import 'unfinished_move_notice.dart';

bool asksQuestions(BridgeRequest? request) =>
    request != null && request.approval == null;

class const ActionArea({
  super.key,
  required final SessionState state,
  required final TextEditingController composer,
  final FocusNode? composerFocus,
  final ChatSettingsController? chatSettings,
  final bool Function()? shown,
  final ValueChanged<String>? openFile,
}) extends StatefulWidget {
  @override
  State<ActionArea> createState() => _ActionAreaState();
}

class _ActionAreaState() extends State<ActionArea> with Listening {
  bool _questioning = false;

  @override
  void initState() {
    super.initState();
    _questioning = asksQuestions(widget.state.thread.request.value);
    listen(widget.state.thread.request, _changed);
  }

  void _changed() {
    final questioning = asksQuestions(widget.state.thread.request.value);
    if (_questioning && !questioning && (widget.shown?.call() ?? true)) {
      afterBuild(() => widget.composerFocus?.requestFocus());
    }
    _questioning = questioning;
  }

  @override
  Widget build(BuildContext context) {
    final state = widget.state;
    return Column(
      mainAxisSize: .min,
      crossAxisAlignment: .stretch,
      children: [
        _HostReconnecting(state: state),
        ModelStandInNotice(state: state),
        _ArrivedWithout(state: state),
        AgentSwitchNotice(state: state),
        ReplyChip(
          state: state,
          focus: widget.composerFocus,
          shown: widget.shown,
        ),
        Flexible(
          child: ListenableBuilder(
            listenable: .merge([
              state.thread.restricted,
              state.thread.request,
              state.thread.handoff,
              (state.main ?? state).recent,
              state.unfinishedMoves,
            ]),
            builder: (context, _) {
              final move = state.thread.handoff.value;
              final unfinished = state.unfinishedMoves.of(state.thread.key);
              if (move != null) {
                return ConstrainedBox(
                  constraints: const BoxConstraints(
                    minHeight: actionAreaHeight,
                  ),
                  child:
                      move.state == .departed &&
                          unfinished != null &&
                          !unfinished.arrived
                      ? UnfinishedMoveNotice(
                          state: state,
                          unfinished: unfinished,
                          onOpen: () =>
                              unawaited(state.openHandoffTarget(move)),
                        )
                      : HandoffNotice(
                          state: state,
                          handoff: move,
                          onRetry: () =>
                              unawaited(handoffOpenThread(context, state)),
                        ),
                );
              }
              if (state.thread.listed?.thread.signals.providerSubagent ??
                  false) {
                return ProviderSubagentBar(state: state);
              }
              if (state.thread.restricted.value) {
                return SingleChildScrollView(
                  child: Column(
                    crossAxisAlignment: .start,
                    children: [
                      Text(
                        'This thread can’t continue in Liquid',
                        style: TextStyle(
                          color: context.ws.warning,
                          fontWeight: WsMetrics.fwSemibold,
                        ),
                      ),
                      const Text(
                        'This thread started with restricted access. Continuing would require Full Access. Liquid left its restrictions in place and sent no message.',
                      ),
                    ],
                  ),
                );
              }
              final request = state.thread.request.value;
              return request != null && request.approval == null
                  ? SizedBox(
                      height: actionAreaHeight,
                      child: QuestionCard(
                        key: ValueKey(request.id),
                        request: request,
                        thread: state.thread,
                      ),
                    )
                  : Composer(
                      state: state,
                      controller: widget.composer,
                      focusNode: widget.composerFocus,
                      chatSettings: widget.chatSettings,
                      shown: widget.shown,
                      openFile: widget.openFile,
                    );
            },
          ),
        ),
      ],
    );
  }
}

class const _ArrivedWithout({required final SessionState state})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: .merge([state.unfinishedMoves, state.thread.handoff]),
    builder: (context, _) {
      final unfinished = state.unfinishedMoves.of(state.thread.key);
      if (unfinished == null ||
          !unfinished.arrived ||
          state.thread.handoff.value != null) {
        return const SizedBox.shrink();
      }
      return Padding(
        padding: const .only(bottom: WsMetrics.space2),
        child: UnfinishedMoveNotice(state: state, unfinished: unfinished),
      );
    },
  );
}

const reconnectWarningGrace = Duration(seconds: 2);

class const _HostReconnecting({required final SessionState state})
    extends StatefulWidget {
  @override
  State<_HostReconnecting> createState() => _HostReconnectingState();
}

class _HostReconnectingState() extends State<_HostReconnecting> with Listening {
  Timer? _grace;
  bool _elapsed = false;

  @override
  void initState() {
    super.initState();
    listen(widget.state.sessionProblem, _changed);
    _changed();
  }

  @override
  void dispose() {
    _grace?.cancel();
    super.dispose();
  }

  void _changed() {
    if (widget.state.sessionProblem.value == null) {
      _grace?.cancel();
      _grace = null;
      if (_elapsed) setState(() => _elapsed = false);
    } else if (_grace == null && !_elapsed) {
      _grace = Timer(reconnectWarningGrace, () {
        _grace = null;
        setState(() => _elapsed = true);
      });
    }
  }

  @override
  Widget build(BuildContext context) => _elapsed
      ? ListenableBuilder(
          listenable: .merge([
            widget.state.sessionProblem,
            widget.state.thread.hostName,
          ]),
          builder: (context, _) {
            final problem = widget.state.sessionProblem.value;
            if (problem == null) return const SizedBox.shrink();
            final label =
                widget.state.thread.hostName.value ?? 'The agent host';
            return Padding(
              padding: const .only(bottom: WsMetrics.space3),
              child: WarningNotice('$label is reconnecting. $problem'),
            );
          },
        )
      : const SizedBox.shrink();
}
