import 'dart:async';

import 'package:flutter/material.dart';

import '../controls.dart';
import '../menu.dart';
import '../rust/api/events.dart';
import '../session/session_state.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

class ApprovalRow extends StatelessWidget {
  const ApprovalRow({
    super.key,
    required this.state,
    required this.request,
    required this.approval,
  });

  final SessionState state;
  final BridgeRequest request;
  final BridgeApproval approval;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final options = approval.options.isEmpty
        ? _defaultOptions
        : approval.options;
    final primary = [
      for (final option in options)
        if (option.decision == 'decline' || option.decision == 'accept') option,
    ];
    final more = [
      for (final option in options)
        if (option.decision != 'decline' && option.decision != 'accept') option,
    ];
    void answer(BridgeApprovalOption option) =>
        unawaited(state.thread.respond(request, option.decision));
    final small = TextStyle(color: ws.textMuted, fontSize: WsMetrics.fsCompact);
    return Container(
      padding: const EdgeInsets.all(WsMetrics.space4),
      decoration: BoxDecoration(
        color: ws.subtle,
        borderRadius: BorderRadius.circular(WsMetrics.radius),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        spacing: WsMetrics.space2,
        children: [
          Text(
            _approvalTitle(approval.kind),
            style: Theme.of(context).textTheme.labelMedium,
          ),
          ConstrainedBox(
            constraints: const BoxConstraints(maxHeight: 160),
            child: SingleChildScrollView(
              child: SelectableText(approval.prompt, style: monoStyle(context)),
            ),
          ),
          if (approval.reason case final reason?) Text(reason, style: small),
          Row(
            spacing: WsMetrics.space3,
            children: [
              Icon(LucideIcons.shield, size: 12, color: ws.warning),
              Text(
                'Waiting for approval',
                style: TextStyle(
                  color: ws.warning,
                  fontSize: WsMetrics.fsCompact,
                ),
              ),
              const Spacer(),
              for (final option in primary) _answerButton(option, answer),
              if (more.isNotEmpty)
                MenuButton<BridgeApprovalOption>(
                  tooltip: 'More approval options',
                  onSelected: answer,
                  entries: (choose) => [
                    for (final option in more)
                      MenuRow(label: option.label, onTap: () => choose(option)),
                  ],
                  child: Padding(
                    padding: const EdgeInsets.symmetric(
                      horizontal: WsMetrics.space3,
                    ),
                    child: Text('More', style: small),
                  ),
                ),
            ],
          ),
        ],
      ),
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
