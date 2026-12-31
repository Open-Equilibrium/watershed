import 'dart:async';

import 'package:flutter/material.dart';

import '../rust/api/workspace.dart';
import '../rust/third_party/liquid_core.dart';
import '../session/agents_state.dart';
import '../session/session_state.dart';
import '../text.dart';
import '../workspace/app_draft.dart';
import '../workspace/moved_rows.dart' show workOn;
import '../workspace/row_agents.dart' show RowAgents, RowWork;
import '../workspace/workspace_state.dart';
import 'agent_ask.dart';
import 'draft_card.dart';
import 'grant_ask.dart';
import 'proposal_ask.dart';
import 'routine_request_card.dart';
import 'routine_requests.dart';
import 'thread_asks.dart';

class AgentCards({
  required final SessionState state,
  required final WorkspaceState workspace,
  required final bool Function() showsThread,
  required final VoidCallback openScheduledTasks,
}) {
  this {
    _seen = _news().keys.toSet();
    _work.addListener(_announce);
  }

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
    state.outcomes,
    routines.changes,
    state.recent,
  ]);

  void dispose() {
    _work.removeListener(_announce);
    routines.dispose();
  }

  ThreadKey? keyOf(String? host, String? thread) =>
      host == null || host.isEmpty || thread == null
      ? null
      : (environment: host, thread: thread);

  AskHead headOf(
    String id,
    IconData icon,
    String title,
    String? host,
    String? at, [
    int? askedMs,
  ]) {
    final thread = (environment: host ?? '', thread: at ?? '');
    return AskHead(
      state: state,
      id: id,
      icon: icon,
      title: title,
      asker: nameOf(thread),
      thread: thread,
      askedMs: askedMs,
    );
  }

  List<AskCard> get asks => [
    for (final grant in workspace.agentWork.grants.value)
      if (grant.state == .requested && keyOf(grant.host, grant.thread) != null)
        GrantAsk(this, grant),
    for (final proposal in workspace.agentWork.proposals.value)
      if (keyOf(proposal.host, proposal.thread) != null)
        ProposalAsk(this, proposal),
    for (final request in routines.open)
      if (!state.outcomes.value.containsKey('routine ${request.id}'))
        RoutineAsk(this, request),
  ];

  List<AskCard> asksOf(ThreadKey thread) => [
    for (final ask in asks)
      if (ask.head.thread == thread &&
          (ask is! RoutineAsk || listed(thread) != null))
        ask,
  ];

  List<Widget> linesOf(ThreadKey thread) => [
    for (final grant in workspace.agentWork.grants.value)
      if (keyOf(grant.host, grant.thread) == thread &&
          grant.state != .revoked &&
          grant.state != .requested)
        GrantLine(
          key: ValueKey('grant ${grant.host} ${grant.thread}'),
          cards: this,
          grant: grant,
        ),
    for (final card in _drafts)
      if (_threadOf(card) == thread) card,
  ];

  List<Widget> get withoutChat => [
    for (final ask in asks)
      if (ask is RoutineAsk && listed(ask.head.thread!) == null) ask,
    ...endedAsks(
      state,
      (id, ended) =>
          id is String && id.startsWith('routine ') && ended.thread == null,
    ),
  ];

  ThreadKey? _threadOf(DraftCard card) =>
      keyOf(card.draft.host, card.draft.thread);

  Iterable<DraftCard> get _drafts sync* {
    for (final MapEntry(key: id, value: summary)
        in workspace.agentWork.drafts.value.entries) {
      if ((summary.draft, _appNamed(id)) case (final draft?, final app?)
          when draft.check != null) {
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
        keyOf(grant.host, grant.thread) == thread &&
        grant.profile == workspace.builtInAgent,
  );

  Map<String, (ThreadKey, String)> _news() => {
    for (final ask in asks)
      ask.head.id: (ask.head.thread!, '${ask.head.asker} ${ask.news}'),
    for (final card in _drafts)
      if (_threadOf(card) case final thread?)
        'draft ${card.app.id}': (
          thread,
          '${nameOf(thread)} has a checked draft of ${card.app.name}',
        ),
  };

  void _announce() {
    final now = _news();
    final fresh = [
      for (final entry in now.entries)
        if (!_seen.contains(entry.key)) entry,
    ];
    _seen = now.keys.toSet();
    for (final MapEntry(:key, value: (thread, text)) in fresh) {
      if (_visible(thread)) continue;
      final request = key.startsWith('routine ');
      state.notify(.info, text, open: () => open(thread, request: request));
    }
  }

  bool _visible(ThreadKey thread) =>
      state.thread.session != null &&
      state.thread.key == thread &&
      showsThread();

  HostThread? listed(ThreadKey key) =>
      key.environment == '' || key.thread.isEmpty
      ? null
      : state.listedThread(key.thread, state.hostIn(key.environment!)?.host);

  void open(ThreadKey thread, {required bool request}) {
    final hosted = _hostedOf(thread);
    final listed = this.listed(thread);
    if (request && listed == null) return openScheduledTasks();
    state.revealThread?.call();
    unawaited(switch ((hosted, listed)) {
      (final hosted?, _) => state.agents.show(hosted, thread.thread),
      (_, final listed?) => state.openListed(listed),
      _ => state.openSource(thread.thread, environment: thread.environment!),
    });
  }

  String _nameOfGrant(BridgeAgentGrant grant) =>
      nameOf((environment: grant.host, thread: grant.thread));

  Future<String?> allow(
    BridgeAgentGrant grant, {
    required String role,
    String? area,
    int? expires,
  }) => _try(
    'allow the access',
    () => workspace.workspace.allowAgentGrant(
      host: grant.host,
      thread: grant.thread,
      profile: grant.profile,
      role: role,
      area: area,
      expires: expires,
    ),
  );

  Future<String?> deny(BridgeAgentGrant grant) => _try(
    'decline the access',
    () => workspace.workspace.denyAgentGrant(
      host: grant.host,
      thread: grant.thread,
    ),
  );

  Future<void> revoke(BridgeAgentGrant grant) async {
    final failure = await _try(
      'revoke ${_nameOfGrant(grant)}’s access',
      () => workspace.workspace.revokeAgentGrant(
        host: grant.host,
        thread: grant.thread,
      ),
    );
    if (failure != null) state.notify(.error, failure);
  }

  Future<BridgeProposal?> proposalNow(String id) async {
    await workspace.agentWork.readProposals();
    return workspace.agentWork.proposals.value
        .where((known) => known.id == id)
        .firstOrNull;
  }

  Future<({bool settled, String? failure})> approve(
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
        return (settled: true, failure: _failure(what, error));
      }
      if (work != null) {
        busy(agents, work);
        return (settled: true, failure: null);
      }
    }
    var settled = true;
    final failure = await _try(what, () async {
      settled =
          await workspace.direct(
            (workspace) => workspace.approve(
              proposal: proposal.id,
              told: proposal.loss?.mark,
            ),
            (_) => null,
          ) !=
          null;
      if (settled) _decided(proposal, allowed: true);
    });
    return (settled: settled, failure: failure);
  }

  Future<String?> denyProposal(BridgeProposal proposal) =>
      _try('decline the change', () async {
        await workspace.workspace.deny(proposal: proposal.id);
        _decided(proposal, allowed: false);
      });

  void _decided(BridgeProposal proposal, {required bool allowed}) =>
      state.ended(
        'proposal ${proposal.id}',
        'Proposed change · ${allowed ? 'Allowed' : 'Declined'} · '
            '${proposal.description}',
        thread: keyOf(proposal.host, proposal.thread),
        done: allowed,
      );

  static String _failure(String what, Object error) =>
      'Could not $what, and nothing changed: ${messageOf(error)}';

  Future<String?> _try(String what, Future<void> Function() change) async {
    try {
      await change();
      return null;
    } on Object catch (error) {
      return _failure(what, error);
    }
  }
}
