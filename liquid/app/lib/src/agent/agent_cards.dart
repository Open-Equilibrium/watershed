import 'dart:async';

import 'package:flutter/material.dart';

import '../rust/api/workspace.dart';
import '../session/agents_state.dart';
import '../session/session_state.dart';
import '../workspace/app_draft.dart';
import '../workspace/workspace_state.dart';
import 'agent_card_frame.dart';
import 'draft_card.dart';
import 'grant_card.dart';
import 'proposal_card.dart';

typedef ProposalDecision = ({String thread, String description, bool allowed});

class AgentCards {
  AgentCards({
    required this.state,
    required this.workspace,
    required this.showsThread,
  }) {
    _seen = _pending().keys.toSet();
    _work.addListener(_announce);
  }

  final SessionState state;
  final WorkspaceState workspace;
  final bool Function() showsThread;

  final decided = ValueNotifier<Map<String, ProposalDecision>>(const {});

  Set<String> _seen = const {};

  late final _work = Listenable.merge([
    workspace.agentWork.grants,
    workspace.agentWork.proposals,
    workspace.agentWork.drafts,
  ]);

  late final changes = Listenable.merge([_work, workspace.apps, decided]);

  void dispose() {
    _work.removeListener(_announce);
    decided.dispose();
  }

  List<Widget> of(String? thread) => [
    if (thread != null) ...[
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
      for (final draft in _drafts(thread)) draft,
      for (final MapEntry(:key, :value) in decided.value.entries)
        if (value.thread == thread)
          CardLine(
            key: ValueKey('decided $key'),
            '${value.allowed ? 'Allowed' : 'Denied'} · ${value.description}',
          ),
    ],
  ];

  Iterable<Widget> _drafts(String thread) sync* {
    for (final MapEntry(key: id, value: summary)
        in workspace.agentWork.drafts.value.entries) {
      if (summary.draft case final draft?
          when draft.thread == thread && draft.check != null) {
        if (_appNamed(id) case final app?) {
          yield DraftCard(
            key: ValueKey('draft $id'),
            workspace: workspace,
            app: app,
            draft: draft,
            next: nextAppVersion(summary.versions),
            agents: state.agents.list.value,
          );
        }
      }
    }
  }

  BridgeAppEntry? _appNamed(String id) =>
      workspace.apps.value.where((app) => app.id == id).firstOrNull;

  HostAgent? _hostedOf(String thread) => state.agents.list.value
      .where((hosted) => hosted.agent.threads.contains(thread))
      .firstOrNull;

  String nameOf(String thread) =>
      _hostedOf(thread)?.name ??
      (_builtInThread(thread) ? 'Tide' : 'The agent');

  bool _builtInThread(String thread) => workspace.agentWork.grants.value.any(
    (grant) =>
        grant.thread == thread && grant.profile == workspace.builtInAgent,
  );

  Map<String, (String, String)> _pending() => {
    for (final grant in workspace.agentWork.grants.value)
      if (grant.state == BridgeGrantState.requested)
        'grant ${grant.thread}': (
          grant.thread,
          '${nameOf(grant.thread)} wants to work in your Workspace',
        ),
    for (final proposal in workspace.agentWork.proposals.value)
      if (proposal.thread case final thread?)
        'proposal ${proposal.id}': (
          thread,
          '${nameOf(thread)} proposes a change',
        ),
    for (final MapEntry(key: id, value: summary)
        in workspace.agentWork.drafts.value.entries)
      if (summary.draft case BridgeAppDraft(
        thread: final thread?,
        check: final _?,
      ))
        if (_appNamed(id) case final app?)
          'draft $id': (
            thread,
            '${nameOf(thread)} has a checked draft of ${app.name}',
          ),
  };

  void _announce() {
    final now = _pending();
    final fresh = [
      for (final entry in now.entries)
        if (!_seen.contains(entry.key)) entry.value,
    ];
    _seen = now.keys.toSet();
    for (final (thread, text) in fresh) {
      if (!_visible(thread)) _notify(thread, text);
    }
  }

  bool _visible(String thread) =>
      state.thread.session?.id == thread && showsThread();

  HostThread? _listed(String thread) =>
      state.listedThread(thread, state.thread.host) ??
      state.recent.value
          .where((listed) => listed.thread.id == thread)
          .firstOrNull;

  void _notify(String thread, String text) {
    final hosted = _hostedOf(thread);
    state.notify(
      NoticeLevel.info,
      text,
      open: () {
        final listed = hosted == null ? _listed(thread) : null;
        if (hosted != null || listed != null || state.thread.root != null) {
          state.revealThread?.call();
        }
        unawaited(switch ((hosted, listed)) {
          (final hosted?, _) => state.agents.show(hosted, thread),
          (_, final listed?) => state.openListed(listed),
          _ => state.thread.openRelated(thread),
        });
      },
    );
  }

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
