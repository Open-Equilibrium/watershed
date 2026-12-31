import 'dart:async';

import 'package:flutter/material.dart';

import '../owns.dart';
import '../rust/api/timeline.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import 'agent_ask.dart';
import 'handoff_dialog.dart';
import 'session_card_rows.dart';
import 'thread_asks.dart';
import '../rust/third_party/meta_harness_core.dart';

class MoveAsk(
  final SessionState state,
  final ThreadSession thread,
  final BridgeChatEvent event,
  final HandoffRequest request,
) extends StatefulWidget with AskCard {
  this : super(key: ValueKey(request.id));

  @override
  AskHead get head => thread.headed(
    state,
    request.id,
    LucideIcons.monitorUp,
    'Move this thread to another agent host?',
  );

  @override
  State<MoveAsk> createState() => _MoveAskState();
}

class _MoveAskState() extends State<MoveAsk> with Owns {
  late final _listed = widget.thread.listed;
  late final _model = _listed == null
      ? null
      : handoffModelOf(widget.state, _listed, request: widget.request);

  @override
  void initState() {
    super.initState();
    listen(_model, () => setState(() {}));
    unawaited(_model?.load());
  }

  Future<String?> _move(BuildContext _) async {
    final label = _model!.selected!.label;
    try {
      await _model.start();
      return null;
    } on Object catch (error) {
      return moveFailure(label, error);
    }
  }

  String? _more(BuildContext context) {
    final model = _model!;
    handoffSession(
      context,
      widget.state,
      _listed!,
      asked: model,
    ).whenComplete(() => model.bringConfiguration = false).ignore();
    return null;
  }

  AskAnswer get _main => _model?.needsProject ?? false
      ? AskAnswer('Move…', _more)
      : AskAnswer(
          'Move',
          _move,
          blocked: _model == null
              ? 'This thread is not listed on its agent host'
              : _model.blocked,
        );

  @override
  Widget build(BuildContext context) {
    final MoveAsk(:state, :thread, :event, :request) = widget;
    final model = _model;
    final selected = model?.selected;
    final suggested = event.to;
    final options = model?.options ?? const [];
    String named(String label, String environment) =>
        environment == request.environment
        ? '$label, suggested by the agent'
        : label;
    final note = model == null || selected == null
        ? null
        : configurationNote(model, selected.label);
    final agent = _listed == null ? null : state.agents.movingWith(_listed);
    return AgentAskCard(
      widget.head,
      AgentAsk(
        host: state.hostNameOf(thread.address),
        box: [
          CardChoice<String>(
            label: 'Agent host',
            value: selected == null
                ? model == null || !model.loaded
                      ? 'Asking…'
                      : 'Choose'
                : named(selected.label, selected.environmentId),
            options: [
              for (final option in options)
                (
                  option.environmentId,
                  named(option.label, option.environmentId),
                ),
            ],
            describe: (id) => options
                .where((option) => option.environmentId == id)
                .firstOrNull
                ?.reason,
            onSelect: (id) => unawaited(
              model!.select(
                options.firstWhere((option) => option.environmentId == id),
              ),
            ),
          ),
          if (suggested != null &&
              options.every(
                (option) => option.environmentId != request.environment,
              ))
            AskMuted('The agent suggests $suggested.'),
          if (event.note case final note?) ...[
            const AskMuted('There it continues with'),
            AskQuote(note),
          ],
          if (note != null) AskMuted(note),
          if (agent != null) AskMuted(movesWith(agent, model!)),
        ],
        then: moveTakesAlong,
        about: (selected?.environmentId, note),
        note: switch (model?.problem) {
          final problem? => (.danger, problem),
          null => null,
        },
        refusal: AskAnswer('Not now', (_) => thread.declineHandoff(request.id)),
        main: _main,
        more: [
          if (model != null && model.differences.isNotEmpty)
            AskAnswer('Choose the configuration…', _more),
        ],
      ),
    );
  }
}
