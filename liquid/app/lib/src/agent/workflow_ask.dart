import 'package:flutter/material.dart';

import '../owns.dart';
import '../pasted_keys/key_pastes.dart';
import '../rust/api/workflows.dart';
import '../session/session_state.dart';
import '../shortcuts/keymap.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import 'agent_ask.dart';
import 'ask_choice.dart';

String questionKey(BridgeWorkflowQuestion question) =>
    '${question.runId}\u0000${question.name}\u0000${question.asked}';

class const WorkflowAsk({
  super.key,
  required final SessionState state,
  required final BridgeWorkflowQuestion question,
  required final String? runTitle,
  required final Future<String?> Function(String choice, String? reason)
  onAnswer,
}) extends StatefulWidget {
  @override
  State<WorkflowAsk> createState() => _WorkflowAskState();
}

class _WorkflowAskState() extends State<WorkflowAsk> with Owns {
  final _card = GlobalKey<AgentAskCardState>();
  late final _reason = own(TextEditingController());
  BridgeWorkflowChoice? _chosen;

  @override
  void initState() {
    super.initState();
    listen(_reason, () => setState(() {}));
  }

  AskAnswer get _main {
    final chosen = _chosen;
    final reason = _reason.text.trim();
    return AskAnswer(
      'Submit answer',
      blocked: chosen == null
          ? 'Choose an answer first'
          : chosen.requireReason && reason.isEmpty
          ? '${chosen.shown} needs a reason'
          : null,
      (_) => widget.onAnswer(chosen!.value, reason.isEmpty ? null : reason),
    );
  }

  @override
  Widget build(BuildContext context) {
    final WorkflowAsk(:state, :question, :runTitle) = widget;
    void submit() => _card.currentState?.byKey(_main);
    return CallbackShortcuts(
      bindings: {
        withLead(.enter): submit,
        const SingleActivator(.enter, control: true): submit,
      },
      child: AgentAskCard(
        key: _card,
        AskHead(
          state: state,
          id: questionKey(question),
          icon: LucideIcons.messageCircleQuestion,
          title: question.title,
          asker: runTitle ?? 'This run',
        ),
        AgentAsk(
          host: state.hostNameOf(state.startHostAddress),
          box: [
            AskChoices(
              label: question.title,
              choices: [
                for (final choice in question.choices)
                  (
                    row: null,
                    label: choice.shown,
                    meaning:
                        choice.description ??
                        (choice.requireReason ? 'Needs a reason' : null),
                    chosen: choice == _chosen,
                    onTap: () => setState(() => _chosen = choice),
                  ),
              ],
            ),
            WithoutKeys(
              builder: (keys) => TextField(
                key: ValueKey('reason ${question.runId} ${question.name}'),
                controller: _reason,
                minLines: 1,
                maxLines: 4,
                style: compactStyle(context.ws.text),
                decoration: InputDecoration(
                  isDense: true,
                  hintText: (_chosen?.requireReason ?? false)
                      ? 'Reason'
                      : 'Reason, if you want to give one',
                  hintStyle: TextStyle(color: context.ws.textFaint),
                  border: const OutlineInputBorder(),
                ),
                inputFormatters: [keys],
                contextMenuBuilder: keys.menu,
              ),
            ),
          ],
          then: 'The run goes on with your answer.',
          main: _main,
        ),
      ),
    );
  }
}
