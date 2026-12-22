import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../menu.dart';
import '../rust/api/events.dart';
import '../session/project_approvals.dart';
import '../session/session_state.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'agent_card_frame.dart';

class ApprovalRow extends StatelessWidget {
  const ApprovalRow({
    super.key,
    required this.state,
    required this.thread,
    required this.request,
    required this.approval,
  });

  final SessionState state;
  final ThreadSession thread;
  final BridgeRequest request;
  final BridgeApproval approval;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([
      thread.lineage,
      state.agents.list,
      state.recent,
      state.main?.current,
    ]),
    builder: (context, _) => _card(context),
  );

  Widget _card(BuildContext context) {
    final ws = context.ws;
    final forProject = offersProjectApproval(state);
    final options = approval.options.isEmpty
        ? _defaultOptions
        : approval.options;
    final primary = [
      for (final option in options)
        if (!option.forProject &&
            (option.decision == 'decline' || option.decision == 'accept'))
          option,
    ];
    final more = [
      for (final option in options)
        if (option.forProject
            ? forProject
            : option.decision != 'decline' && option.decision != 'accept')
          option,
    ];
    void answer(BridgeApprovalOption option) =>
        unawaited(thread.respond(request, option.decision));
    final small = compactStyle(ws.textMuted);
    return AgentCardFrame(
      title: _approvalTitle(approval.kind),
      spacing: WsMetrics.space3,
      iconSize: 12,
      actions: [
        for (final option in primary) _answerButton(option, answer),
        if (more.isNotEmpty)
          MenuButton<BridgeApprovalOption>(
            tooltip: 'More approval options',
            onSelected: answer,
            entries: (choose) => [
              for (final option in more)
                MenuRow(
                  label: option.forProject
                      ? 'Always allow in this project'
                      : option.label,
                  onTap: () => choose(option),
                ),
            ],
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space3),
              child: Text('More', style: small),
            ),
          ),
      ],
      children: [
        ConstrainedBox(
          constraints: const BoxConstraints(maxHeight: 160),
          child: SingleChildScrollView(
            child: SelectableText(approval.prompt, style: monoStyle(context)),
          ),
        ),
        if (approval.reason case final reason?) Text(reason, style: small),
      ],
    );
  }

  Widget _answerButton(
    BridgeApprovalOption option,
    void Function(BridgeApprovalOption) answer,
  ) {
    final button = option.decision == 'accept'
        ? PrimaryButton(label: option.label, onPressed: () => answer(option))
        : SecondaryButton(label: option.label, onPressed: () => answer(option));
    final warning = option.warning;
    return warning == null ? button : Tooltip(message: warning, child: button);
  }
}

const _defaultOptions = [
  BridgeApprovalOption(decision: 'cancel', label: 'Cancel'),
  BridgeApprovalOption(decision: 'decline', label: 'Decline'),
  BridgeApprovalOption(
    decision: 'acceptForSession',
    label: 'Always allow this thread',
  ),
  BridgeApprovalOption(decision: 'accept', label: 'Approve'),
];

String _approvalTitle(String kind) => switch (kind) {
  'command' => 'Command approval',
  'file_change' || 'file-change' => 'File change approval',
  'file_read' || 'file-read' => 'File read approval',
  'permission' => 'App permission approval',
  'mcp-elicitation' => 'App access approval',
  _ => 'Approval',
};
