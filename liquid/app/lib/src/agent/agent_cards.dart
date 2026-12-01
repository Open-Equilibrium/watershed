import 'package:flutter/material.dart';

import '../rust/api/workspace.dart';
import '../session/session_state.dart';
import '../workspace/app_draft.dart';
import '../workspace/workspace_state.dart';
import 'agent_card_frame.dart';
import 'draft_card.dart';
import 'grant_card.dart';
import 'proposal_card.dart';

typedef ProposalDecision = ({String thread, String description, bool allowed});

class AgentCards {
  AgentCards({required this.state, required this.workspace});

  final SessionState state;
  final WorkspaceState workspace;

  final decided = ValueNotifier<Map<String, ProposalDecision>>(const {});

  Listenable get changes => Listenable.merge([
    workspace.agentWork.grants,
    workspace.agentWork.proposals,
    decided,
  ]);

  void dispose() => decided.dispose();

  List<Widget> of(String? thread) => [
    if (thread != null) ...[
      for (final MapEntry(key: id, value: summary)
          in workspace.agentWork.drafts.value.entries)
        if (summary.draft case final draft?
            when draft.thread == thread && draft.check != null)
          if (workspace.apps.value.where((app) => app.id == id).firstOrNull
              case final app?)
            DraftCard(
              key: ValueKey('draft $id'),
              workspace: workspace,
              app: app,
              draft: draft,
              next: nextAppVersion(summary.versions),
            ),
      for (final grant in workspace.agentWork.grants.value)
        if (grant.thread == thread && grant.state != BridgeGrantState.revoked)
          GrantCard(
            key: ValueKey('grant ${grant.thread}'),
            cards: this,
            grant: grant,
            name: nameOf(thread),
          ),
      for (final proposal in workspace.agentWork.proposals.value)
        if (proposal.thread == thread)
          ProposalCard(
            key: ValueKey('proposal ${proposal.id}'),
            cards: this,
            thread: thread,
            proposal: proposal,
            name: nameOf(thread),
          ),
      for (final MapEntry(:key, :value) in decided.value.entries)
        if (value.thread == thread)
          CardLine(
            key: ValueKey('decided $key'),
            '${value.allowed ? 'Allowed' : 'Denied'} · ${value.description}',
          ),
    ],
  ];

  String nameOf(String thread) =>
      state.agents.ofThread(thread, state.sessionAddress)?.name ?? 'The agent';

  Future<void> allow(
    BridgeAgentGrant grant, {
    required String role,
    String? area,
    int? expires,
  }) => _decide(
    'allow ${nameOf(grant.thread)}’s access',
    () => workspace.workspace.allowAgentGrant(
      thread: grant.thread,
      profile: grant.profile,
      role: role,
      area: area,
      expires: expires,
    ),
  );

  Future<void> deny(BridgeAgentGrant grant) => _decide(
    'deny ${nameOf(grant.thread)}’s access',
    () => workspace.workspace.denyAgentGrant(thread: grant.thread),
  );

  Future<void> revoke(BridgeAgentGrant grant) => _decide(
    'revoke ${nameOf(grant.thread)}’s access',
    () => workspace.workspace.revokeAgentGrant(thread: grant.thread),
  );

  Future<void> approve(String thread, BridgeProposal proposal) => _settle(
    'approve the change',
    thread,
    proposal,
    true,
    () => workspace.workspace.approve(proposal: proposal.id),
  );

  Future<void> denyProposal(String thread, BridgeProposal proposal) => _settle(
    'deny the change',
    thread,
    proposal,
    false,
    () => workspace.workspace.deny(proposal: proposal.id),
  );

  Future<void> _settle(
    String what,
    String thread,
    BridgeProposal proposal,
    bool allowed,
    Future<String> Function() change,
  ) async {
    try {
      await change();
      decided.value = {
        ...decided.value,
        proposal.id: (
          thread: thread,
          description: proposal.description,
          allowed: allowed,
        ),
      };
    } on Object catch (error) {
      state.notify(
        NoticeLevel.error,
        'Could not $what, and nothing changed: $error',
      );
    }
  }

  Future<void> _decide(String what, Future<String> Function() change) async {
    try {
      await change();
    } on Object catch (error) {
      state.notify(
        NoticeLevel.error,
        'Could not $what, and nothing changed: $error',
      );
    }
  }
}
