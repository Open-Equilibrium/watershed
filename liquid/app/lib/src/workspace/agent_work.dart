import 'dart:async';

import 'package:flutter/foundation.dart';

import '../rust/api/workspace.dart';
import 'follow.dart';
import 'workspace_state.dart';

class AgentWork {
  AgentWork(this._state);

  final WorkspaceState _state;

  final grants = ValueNotifier<List<BridgeAgentGrant>>(const []);
  final proposals = ValueNotifier<List<BridgeProposal>>(const []);
  final drafts = ValueNotifier<Map<String, BridgeApp>>(const {});

  final _subscriptions = <StreamSubscription<BridgeChange>>[];
  final _appWatch = <String, StreamSubscription<BridgeChange>>{};
  bool _closed = false;

  void start() {
    _subscriptions
      ..add(
        _watch(
          const BridgeResource(kind: BridgeResourceKind.workspace),
          _readGrants,
        ),
      )
      ..add(
        _watch(
          const BridgeResource(kind: BridgeResourceKind.proposals),
          _readProposals,
        ),
      );
  }

  void watchApps(List<BridgeAppEntry> apps) {
    final wanted = {for (final app in apps) app.id};
    for (final gone
        in _appWatch.keys.where((id) => !wanted.contains(id)).toList()) {
      unawaited(_appWatch.remove(gone)!.cancel());
    }
    drafts.value = {
      for (final MapEntry(:key, :value) in drafts.value.entries)
        if (wanted.contains(key)) key: value,
    };
    for (final app in apps) {
      _appWatch.putIfAbsent(
        app.id,
        () => _watch(
          BridgeResource(kind: BridgeResourceKind.app, block: app.id),
          () => _readDraft(app),
        ),
      );
    }
  }

  StreamSubscription<BridgeChange> _watch(
    BridgeResource resource,
    Future<void> Function() read,
  ) => follow(_state.workspace, resource).listen((_) {
    if (!_closed) unawaited(read().catchError(_state.readFailed));
  }, onError: _state.readFailed);

  Future<void> _readGrants() async {
    final answer = await _state.read(query(BridgeQueryKind.agentGrants));
    if (!_closed) grants.value = answer.agentGrants;
  }

  Future<void> _readProposals() async {
    final answer = await _state.read(query(BridgeQueryKind.proposals));
    if (!_closed) proposals.value = answer.proposals;
  }

  Future<void> _readDraft(BridgeAppEntry app) async {
    final BridgeApp summary;
    try {
      summary = await _state.appSummary(app, fresh: true);
    } on Object {
      return;
    }
    if (_closed) return;
    final kept = {...drafts.value};
    if (summary.draft?.thread == null) {
      kept.remove(app.id);
    } else {
      kept[app.id] = summary;
    }
    drafts.value = kept;
  }

  void dispose() {
    _closed = true;
    for (final subscription in [..._subscriptions, ..._appWatch.values]) {
      unawaited(subscription.cancel());
    }
    _subscriptions.clear();
    _appWatch.clear();
    grants.dispose();
    proposals.dispose();
    drafts.dispose();
  }
}
