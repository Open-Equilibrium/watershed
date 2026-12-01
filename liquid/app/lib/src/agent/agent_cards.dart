import 'package:flutter/material.dart';

import '../rust/api/workspace.dart';
import '../session/session_state.dart';
import '../workspace/workspace_state.dart';
import 'grant_card.dart';

class AgentCards {
  AgentCards({required this.state, required this.workspace});

  final SessionState state;
  final WorkspaceState workspace;

  Listenable get changes => workspace.agentWork.grants;

  List<Widget> of(String? thread) => [
    for (final grant in workspace.agentWork.grants.value)
      if (grant.thread == thread && grant.state != BridgeGrantState.revoked)
        GrantCard(
          key: ValueKey('grant ${grant.thread}'),
          cards: this,
          grant: grant,
          name: nameOf(grant.thread),
        ),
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
