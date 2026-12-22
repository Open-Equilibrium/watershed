import 'dart:async';

import 'package:flutter/material.dart';

import '../after_build.dart';
import '../controls.dart';
import '../listening.dart';
import '../rust/api/events.dart';
import '../session/session_state.dart';
import '../theme/tokens.g.dart';
import 'chat_settings.dart';
import 'composer.dart';
import 'handoff_dialog.dart';
import 'handoff_notice.dart';
import 'model_stand_in_notice.dart';
import 'provider_subagent_bar.dart';
import 'question_card.dart';
import 'reply_chip.dart';

bool asksQuestions(BridgeRequest? request) =>
    request != null && request.approval == null;

class ActionArea extends StatefulWidget {
  const ActionArea({
    super.key,
    required this.state,
    required this.composer,
    this.composerFocus,
    this.chatSettings,
    this.shown,
  });

  final SessionState state;
  final TextEditingController composer;
  final FocusNode? composerFocus;

  final ChatSettingsController? chatSettings;

  final bool Function()? shown;

  @override
  State<ActionArea> createState() => _ActionAreaState();
}

class _ActionAreaState extends State<ActionArea> with Listening {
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
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        _HostReconnecting(state: state),
        ModelStandInNotice(state: state),
        ReplyChip(
          state: state,
          focus: widget.composerFocus,
          shown: widget.shown,
        ),
        Flexible(
          child: ListenableBuilder(
            listenable: Listenable.merge([
              state.thread.request,
              state.thread.handoff,
              (state.main ?? state).recent,
            ]),
            builder: (context, _) {
              final move = state.thread.handoff.value;
              if (move != null) {
                return SizedBox(
                  height: actionAreaHeight,
                  child: HandoffNotice(
                    state: state,
                    handoff: move,
                    onRetry: () {
                      final listed = state.thread.listed;
                      if (listed != null) {
                        unawaited(
                          handoffSession(
                            context,
                            state,
                            listed,
                            nameOf: (address) =>
                                state.hostLabel?.call(address) ?? 'Agent host',
                          ),
                        );
                      }
                    },
                  ),
                );
              }
              if (state.thread.listed?.thread.signals.providerSubagent ??
                  false) {
                return ProviderSubagentBar(state: state);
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
                    );
            },
          ),
        ),
      ],
    );
  }
}

const reconnectWarningGrace = Duration(seconds: 2);

class _HostReconnecting extends StatefulWidget {
  const _HostReconnecting({required this.state});

  final SessionState state;

  @override
  State<_HostReconnecting> createState() => _HostReconnectingState();
}

class _HostReconnectingState extends State<_HostReconnecting> with Listening {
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
          listenable: Listenable.merge([
            widget.state.sessionProblem,
            widget.state.thread.hostName,
          ]),
          builder: (context, _) {
            final problem = widget.state.sessionProblem.value;
            if (problem == null) return const SizedBox.shrink();
            final label =
                widget.state.thread.hostName.value ?? 'The agent host';
            return Padding(
              padding: const EdgeInsets.only(bottom: WsMetrics.space3),
              child: WarningNotice('$label is reconnecting. $problem'),
            );
          },
        )
      : const SizedBox.shrink();
}
