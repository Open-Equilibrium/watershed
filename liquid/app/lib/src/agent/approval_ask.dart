import 'package:flutter/material.dart';

import '../rust/api/events.dart';
import '../session/project_approvals.dart';
import '../session/projects.dart' show projectName;
import '../session/session_state.dart';
import '../theme/icons.dart';
import 'agent_ask.dart';
import 'ask_text.dart';
import 'thread_asks.dart';

class ApprovalAsk(
  final SessionState state,
  final ThreadSession thread,
  final BridgeRequest request,
) extends StatelessWidget with AskCard, PlainAsk {
  this : super(key: ObjectKey(request));

  @override
  AskHead get head => thread.headed(
    state,
    request.id,
    LucideIcons.shield,
    _title(request.approval!.kind),
  );

  Future<String?> _give(BridgeApprovalOption option) async {
    if (option.forProject && !offersProjectApproval(state, thread)) {
      return 'This project approval is no longer available.';
    }
    final target = thread.key;
    final decision = option.decision;
    final failure = await thread.respond(request, decision);
    if (failure == null) {
      final refused = const {'decline', 'cancel'}.contains(decision);
      final how = switch (decision) {
        _ when refused => 'Declined',
        'accept' => 'Approved once',
        'acceptForSession' => 'Always allowed in this thread',
        _ => 'Always allowed in this project',
      };
      state.ended(
        (target, 'approval', request.turn, request.id),
        '${head.title} · $how',
        code: request.approval!.prompt.replaceAll('\n', ' '),
        done: !refused,
      );
    }
    return failure;
  }

  @override
  Listenable get changes => .merge([
    thread.lineage,
    state.outcomes,
    state.agents.list,
    state.recent,
    (state.main ?? state).current,
  ]);

  @override
  AgentAsk ask(BuildContext context) {
    final approval = request.approval!;
    final answered = state.outcomes.value.containsKey((
      thread.key,
      'approval',
      request.turn,
      request.id,
    ));
    final forProject = offersProjectApproval(state, thread);
    final options = [
      for (final option in approval.options)
        if (!option.forProject || forProject) option,
    ];
    final unread = options.isEmpty;
    if (unread) {
      options.add(
        const BridgeApprovalOption(decision: 'decline', label: 'Decline'),
      );
    }
    BridgeApprovalOption? once(String decision) => options
        .where((option) => !option.forProject && option.decision == decision)
        .firstOrNull;
    final (decline, accept) = (once('decline'), once('accept'));
    AskAnswer answer(BridgeApprovalOption option) => AskAnswer(
      option.forProject ? 'Always allow in this project' : option.label,
      (_) => _give(option),
      blocked: answered ? 'Already answered' : null,
      lasting: option.forProject,
      meaning: option.warning ?? _meaning(option),
    );
    final host = state.hostNameOf(thread.address);
    return AgentAsk(
      readFirst: true,
      box: [
        AskText(
          approval.prompt,
          label: approval.kind == 'command' ? 'Command' : 'Request',
          height: 160,
          code: true,
        ),
        if (approval.reason case final reason?) AskQuote(reason),
      ],
      then: [
        if (unread) 'Liquid cannot read the answers this request offers.',
        if (accept != null)
          '${accept.label} ${_consequence(approval.kind, host, thread.root)}',
        ?accept?.warning,
        if (decline?.warning case final warning?) '${decline!.label}: $warning',
      ].join(' '),
      lasting: (accept?.warning ?? decline?.warning) != null,
      refusal: decline == null ? null : answer(decline),
      main: accept == null ? null : answer(accept),
      more: [
        if (!answered)
          for (final option in options)
            if (option != decline && option != accept) answer(option),
      ],
      note: answered ? (AskTone.quiet, 'Answered') : null,
      host: host,
    );
  }
}

String? _meaning(BridgeApprovalOption option) => option.forProject
    ? 'All its threads then run this tool without asking. Revoke it in '
          'Settings › Providers.'
    : switch (option.decision) {
        'cancel' => 'Declines and stops the turn',
        'acceptForSession' => 'The same request is not asked again here',
        _ => null,
      };

String _title(String kind) => switch (kind) {
  'command' => 'Command approval',
  'file_change' || 'file-change' => 'File change approval',
  'file_read' || 'file-read' => 'File read approval',
  'permission' => 'App permission approval',
  'mcp-elicitation' => 'App access approval',
  _ => 'Approval',
};

String _consequence(String kind, String host, String? root) => switch (kind) {
  'command' =>
    'runs this command once on $host'
        '${root == null ? '' : ', in ${projectName(root)}'}.',
  'mcp-elicitation' => 'lets the agent run this tool once.',
  'file_change' || 'file-change' => 'lets the agent change this once.',
  'file_read' || 'file-read' => 'lets the agent read this once.',
  _ => 'allows this once.',
};

class const ApprovalLine({
  super.key,
  required final SessionState state,
  required final ItemView item,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: .merge([state.outcomes, item.outcome]),
    builder: (context, _) {
      if (state.outcomes.value[(
            state.thread.key,
            'approval',
            item.turn,
            item.requestId,
          )]
          case final ended?) {
        return AskLine.of(ended);
      }
      final declined = item.state == .declined;
      return AskLine(
        'Approval · ${declined ? 'Declined' : 'Answered'}',
        done: !declined,
      );
    },
  );
}
