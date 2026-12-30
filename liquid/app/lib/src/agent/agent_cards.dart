import 'dart:async';

import 'package:flutter/material.dart';

import '../rust/api/workspace.dart';
import '../rust/third_party/liquid_core.dart';
import '../session/agents_state.dart';
import '../session/session_state.dart';
import '../workspace/app_draft.dart';
import '../workspace/moved_rows.dart' show workOn;
import '../workspace/row_agents.dart' show RowAgents, RowWork;
import '../workspace/workspace_state.dart';
import 'agent_card_frame.dart';
import 'draft_card.dart';
import 'grant_card.dart';
import 'proposal_card.dart';
import 'routine_request_card.dart';
import 'routine_requests.dart';

typedef ProposalDecision = ({
  ThreadKey thread,
  String description,
  bool allowed,
});

class AgentCards({
  required final SessionState state,
  required final WorkspaceState workspace,
  required final bool Function() showsThread,
  required final VoidCallback openScheduledTasks,
}) {
  this {
    _seen = _pending().keys.toSet();
    _work.addListener(_announce);
  }

  final decided = ValueNotifier<Map<String, ProposalDecision>>(const {});

  late final routines = RoutineRequests(state, workspace);

  final _names = <ThreadKey, String>{};

  Set<String> _seen = const {};

  late final _work = Listenable.merge([
    workspace.agentWork.grants,
    workspace.agentWork.proposals,
    workspace.agentWork.routines,
    workspace.agentWork.drafts,
  ]);

  late final changes = Listenable.merge([
    _work,
    workspace.apps,
    decided,
    routines.changes,
    state.recent,
  ]);

  void dispose() {
    _work.removeListener(_announce);
    routines.dispose();
    decided.dispose();
  }

  static ThreadKey? _keyOf(String? host, String? thread) =>
      host == null || host.isEmpty || thread == null
      ? null
      : (environment: host, thread: thread);

  List<Widget> of(ThreadKey? thread) => [
    if (thread != null) ...[
      for (final grant in workspace.agentWork.grants.value)
        if (_keyOf(grant.host, grant.thread) == thread &&
            grant.state != .revoked)
          GrantCard(
            key: ValueKey('grant ${grant.thread}'),
            cards: this,
            grant: grant,
            name: nameOf(thread),
          ),
      for (final proposal in workspace.agentWork.proposals.value)
        if (_keyOf(proposal.host, proposal.thread) == thread)
          ProposalCard(
            key: ValueKey('proposal ${proposal.id}'),
            cards: this,
            thread: thread,
            proposal: proposal,
            name: nameOf(thread),
          ),
      ..._requests((asked) => asked == thread && _listed(asked) != null),
      for (final draft in _drafts(thread)) draft,
      for (final MapEntry(:key, :value) in decided.value.entries)
        if (value.thread == thread)
          CardLine(
            key: ValueKey('decided $key'),
            '${value.allowed ? 'Allowed' : 'Denied'} · ${value.description}',
          ),
    ],
  ];

  List<Widget> get withoutChat => _requests((asked) => _listed(asked) == null);

  List<Widget> _requests(bool Function(ThreadKey asked) here) => [
    for (final request in routines.open)
      if (here(request.key) && !routines.settled.value.containsKey(request.id))
        RoutineRequestCard(
          key: ValueKey('routine ${request.id}'),
          requests: routines,
          request: request,
          agent: nameOf(request.key),
        ),
    for (final MapEntry(:key, :value) in routines.settled.value.entries)
      if (here(value.thread))
        SettledRoutineLine(key: ValueKey('settled routine $key'), value),
  ];

  Iterable<Widget> _drafts(ThreadKey thread) sync* {
    for (final MapEntry(key: id, value: summary)
        in workspace.agentWork.drafts.value.entries) {
      if (summary.draft case final draft?
          when _keyOf(draft.host, draft.thread) == thread &&
              draft.check != null) {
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

  AppEntry? _appNamed(String id) =>
      workspace.apps.value.where((app) => app.id == id).firstOrNull;

  HostAgent? _hostedOf(ThreadKey key) => state.agents.list.value
      .where(
        (hosted) =>
            state.environmentOf(hosted.address) == key.environment &&
            hosted.agent.threads.contains(key.thread),
      )
      .firstOrNull;

  String nameOf(ThreadKey thread) {
    final name = _hostedOf(thread)?.name;
    if (name != null) _names[thread] = name;
    final at = thread.environment;
    final apart = at == null || state.hostIn(at) == null;
    return name ??
        (apart ? _names[thread] : null) ??
        (_builtInThread(thread) ? 'Tide' : 'The agent');
  }

  bool _builtInThread(ThreadKey thread) => workspace.agentWork.grants.value.any(
    (grant) =>
        _keyOf(grant.host, grant.thread) == thread &&
        grant.profile == workspace.builtInAgent,
  );

  Map<String, (ThreadKey, String)> _pending() => {
    for (final grant in workspace.agentWork.grants.value)
      if (grant.state == .requested)
        if (_keyOf(grant.host, grant.thread) case final thread?)
          'grant ${grant.host} ${grant.thread}': (
            thread,
            '${nameOf(thread)} wants to work in your Workspace',
          ),
    for (final proposal in workspace.agentWork.proposals.value)
      if (_keyOf(proposal.host, proposal.thread) case final thread?)
        'proposal ${proposal.id}': (
          thread,
          '${nameOf(thread)} proposes a change',
        ),
    for (final request in workspace.agentWork.routines.value)
      'routine ${request.id}': (
        request.key,
        request.damaged
            ? _listed(request.key) == null
                  ? 'A routine request is damaged'
                  : 'A routine request of ${nameOf(request.key)} is damaged'
            : '${nameOf(request.key)} wants to add a routine',
      ),
    for (final MapEntry(key: id, value: summary)
        in workspace.agentWork.drafts.value.entries)
      if (summary.draft case BridgeAppDraft(
        :final host,
        :final thread,
        check: final _?,
      ))
        if ((_keyOf(host, thread), _appNamed(id)) case (
          final thread?,
          final app?,
        ))
          'draft $id': (
            thread,
            '${nameOf(thread)} has a checked draft of ${app.name}',
          ),
  };

  void _announce() {
    final now = _pending();
    final fresh = [
      for (final entry in now.entries)
        if (!_seen.contains(entry.key)) entry,
    ];
    _seen = now.keys.toSet();
    for (final MapEntry(:key, value: (thread, text)) in fresh) {
      if (_visible(thread)) continue;
      _notify(thread, text, request: key.startsWith('routine '));
    }
  }

  bool _visible(ThreadKey thread) =>
      state.thread.session != null &&
      state.thread.key == thread &&
      showsThread();

  HostThread? _listed(ThreadKey key) =>
      key.environment == '' || key.thread.isEmpty
      ? null
      : state.listedThread(key.thread, state.hostIn(key.environment!)?.host);

  void _notify(ThreadKey thread, String text, {required bool request}) {
    final hosted = _hostedOf(thread);
    state.notify(
      .info,
      text,
      open: () {
        final listed = _listed(thread);
        if (request && listed == null) return openScheduledTasks();
        state.revealThread?.call();
        unawaited(switch ((hosted, listed)) {
          (final hosted?, _) => state.agents.show(hosted, thread.thread),
          (_, final listed?) => state.openListed(listed),
          _ => state.openSource(
            thread.thread,
            environment: thread.environment!,
          ),
        });
      },
    );
  }

  String _nameOfGrant(BridgeAgentGrant grant) =>
      nameOf((environment: grant.host, thread: grant.thread));

  Future<void> allow(
    BridgeAgentGrant grant, {
    required String role,
    String? area,
    int? expires,
  }) => _decide(
    'allow ${_nameOfGrant(grant)}’s access',
    () => workspace.workspace.allowAgentGrant(
      host: grant.host,
      thread: grant.thread,
      profile: grant.profile,
      role: role,
      area: area,
      expires: expires,
    ),
  );

  Future<void> deny(BridgeAgentGrant grant) => _decide(
    'deny ${_nameOfGrant(grant)}’s access',
    () => workspace.workspace.denyAgentGrant(
      host: grant.host,
      thread: grant.thread,
    ),
  );

  Future<void> revoke(BridgeAgentGrant grant) => _decide(
    'revoke ${_nameOfGrant(grant)}’s access',
    () => workspace.workspace.revokeAgentGrant(
      host: grant.host,
      thread: grant.thread,
    ),
  );

  Future<BridgeProposal?> proposalNow(String id) async {
    await workspace.agentWork.readProposals();
    return workspace.agentWork.proposals.value
        .where((known) => known.id == id)
        .firstOrNull;
  }

  Future<bool> approve(
    ThreadKey thread,
    BridgeProposal proposal, {
    required void Function(RowAgents agents, RowWork work) busy,
  }) async {
    const what = 'approve the change';
    if (workspace.rowAgents case final agents?) {
      final RowWork? work;
      try {
        final workers = await workspace.workspace.proposedWorkers(
          proposal: proposal.id,
        );
        work = workOn(agents, workers: workers);
      } on Object catch (error) {
        _failed(what, error);
        return true;
      }
      if (work != null) {
        busy(agents, work);
        return true;
      }
    }
    return _settle(
      what,
      thread,
      proposal,
      true,
      () => workspace.workspace.approve(
        proposal: proposal.id,
        told: proposal.loss?.mark,
      ),
    );
  }

  Future<void> denyProposal(ThreadKey thread, BridgeProposal proposal) =>
      _settle(
        'deny the change',
        thread,
        proposal,
        false,
        () => workspace.workspace.deny(proposal: proposal.id),
      );

  void _failed(String what, Object error) =>
      state.notify(.error, 'Could not $what, and nothing changed: $error');

  Future<bool> _settle(
    String what,
    ThreadKey thread,
    BridgeProposal proposal,
    bool allowed,
    Future<String?> Function() change,
  ) async {
    try {
      if (await change() == null) return false;
      decided.value = {
        ...decided.value,
        proposal.id: (
          thread: thread,
          description: proposal.description,
          allowed: allowed,
        ),
      };
    } on Object catch (error) {
      _failed(what, error);
    }
    return true;
  }

  Future<void> _decide(String what, Future<String> Function() change) async {
    try {
      await change();
    } on Object catch (error) {
      _failed(what, error);
    }
  }
}
