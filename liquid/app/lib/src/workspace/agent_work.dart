import 'dart:async';

import 'package:flutter/foundation.dart';

import '../rust/api/hosts.dart';
import '../rust/api/routine_requests.dart';
import '../rust/api/workspace.dart';
import '../rust/third_party/liquid_core.dart';
import 'follow.dart';
import 'workspace_state.dart';

class AgentWork(final WorkspaceState _state) {
  final grants = ValueNotifier<List<BridgeAgentGrant>>(const []);
  final knownHosts = ValueNotifier(const BridgeKnownHosts(linked: []));
  final proposals = ValueNotifier<List<BridgeProposal>>(const []);
  final routines = ValueNotifier<List<BridgeRoutineRequest>>(const []);
  final drafts = ValueNotifier<Map<String, BridgeApp>>(const {});

  final _subscriptions = <StreamSubscription<BridgeChange>>[];
  final _appWatch = <String, StreamSubscription<BridgeChange>>{};
  final _tableWatch = <String, StreamSubscription<BridgeChange>>{};
  bool _closed = false;

  Future<void> start() {
    _subscriptions
      ..add(_watch(const BridgeResource(kind: .workspace), _readGrants))
      ..add(_watch(const BridgeResource(kind: .workspace), readRoutines))
      ..add(_watch(const BridgeResource(kind: .proposals), readProposals));
    return Future.wait([
      _readGrants().catchError(_state.readFailed),
      readProposals().catchError(_state.readFailed),
      readRoutines().catchError(_state.readFailed),
      _state.readApps().catchError(_state.readFailed),
    ]);
  }

  Future<void> watchApps(List<AppEntry> apps) {
    final wanted = {for (final app in apps) app.id};
    for (final gone
        in _appWatch.keys.where((id) => !wanted.contains(id)).toList()) {
      unawaited(_appWatch.remove(gone)!.cancel());
    }
    drafts.value = {
      for (final MapEntry(:key, :value) in drafts.value.entries)
        if (wanted.contains(key)) key: value,
    };
    final added = [
      for (final app in apps)
        if (!_appWatch.containsKey(app.id)) app,
    ];
    for (final app in added) {
      _appWatch[app.id] = _watch(
        BridgeResource(kind: .app, block: app.id),
        () => _readDraft(app),
      );
    }
    return Future.wait([for (final app in added) _readDraft(app)]);
  }

  StreamSubscription<BridgeChange> _watch(
    BridgeResource resource,
    Future<void> Function() read,
  ) => follow(_state.workspace, resource).skip(1).listen((_) {
    if (!_closed) unawaited(read().catchError(_state.readFailed));
  }, onError: _state.readFailed);

  Future<void> _readGrants() async {
    final answer = await _state.read(query(.agentGrants));
    final known = await _state.workspace.knownHosts();
    if (_closed) return;
    grants.value = answer.agentGrants;
    final before = knownHosts.value;
    if (known.thisComputer != before.thisComputer ||
        !listEquals(known.linked, before.linked)) {
      knownHosts.value = known;
    }
  }

  Future<void> readRoutines() async {
    final open = await _state.workspace.routineRequests();
    if (_closed || open.isEmpty && routines.value.isEmpty) return;
    routines.value = open;
  }

  Future<void> readProposals() async {
    final answer = await _state.read(query(.proposals));
    if (_closed) return;
    proposals.value = answer.proposals;
    final tables = {
      for (final proposal in answer.proposals)
        for (final field in proposal.loss?.fields ?? const <BridgeFieldLoss>[])
          field.table,
    };
    _tableWatch.removeWhere((table, watched) {
      if (tables.contains(table)) return false;
      unawaited(watched.cancel());
      return true;
    });
    for (final table in tables) {
      _tableWatch[table] ??= _watch(
        BridgeResource(kind: .table, block: table),
        readProposals,
      );
    }
  }

  Future<void> _readDraft(AppEntry app) async {
    final BridgeApp? drafted;
    try {
      drafted = await _state.agentDraft(app);
    } on Object {
      return;
    }
    if (_closed) return;
    final kept = {...drafts.value};
    if (drafted == null) {
      kept.remove(app.id);
    } else {
      kept[app.id] = drafted;
    }
    drafts.value = kept;
  }

  void dispose() {
    _closed = true;
    for (final subscription in [
      ..._subscriptions,
      ..._appWatch.values,
      ..._tableWatch.values,
    ]) {
      unawaited(subscription.cancel());
    }
    _subscriptions.clear();
    _appWatch.clear();
    _tableWatch.clear();
    grants.dispose();
    knownHosts.dispose();
    proposals.dispose();
    routines.dispose();
    drafts.dispose();
  }
}
