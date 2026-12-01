import 'dart:async';

import 'package:flutter/foundation.dart';

import '../rust/api/workspace.dart';
import 'follow.dart';
import 'workspace_state.dart';

class AgentWork {
  AgentWork(this._state);

  final WorkspaceState _state;

  final grants = ValueNotifier<List<BridgeAgentGrant>>(const []);

  final _subscriptions = <StreamSubscription<BridgeChange>>[];
  bool _closed = false;

  void start() => _watch(
    const BridgeResource(kind: BridgeResourceKind.workspace),
    _readGrants,
  );

  void _watch(BridgeResource resource, Future<void> Function() read) {
    _subscriptions.add(
      follow(_state.workspace, resource).listen((_) {
        if (!_closed) unawaited(read().catchError(_state.readFailed));
      }, onError: _state.readFailed),
    );
  }

  Future<void> _readGrants() async {
    final answer = await _state.read(query(BridgeQueryKind.agentGrants));
    if (!_closed) grants.value = answer.agentGrants;
  }

  void dispose() {
    _closed = true;
    for (final subscription in _subscriptions) {
      unawaited(subscription.cancel());
    }
    _subscriptions.clear();
    grants.dispose();
  }
}
