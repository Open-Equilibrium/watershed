import 'dart:async';

import '../rust/api/replica.dart';
import '../rust/api/workspace.dart';
import 'workspace_state.dart';

int _next = 0;

Stream<BridgeChange> follow(
  LiquidWorkspace workspace,
  BridgeResource resource,
) {
  final subscription = _next++;
  StreamSubscription<BridgeChange>? changes;
  late final StreamController<BridgeChange> controller;
  controller = StreamController<BridgeChange>(
    onListen: () {
      changes = workspace
          .subscribe(subscription: subscription, resource: resource)
          .listen(
            controller.add,
            onError: controller.addError,
            onDone: controller.close,
          );
    },
    onCancel: () async {
      await workspace.close(subscription: subscription);
      await changes?.cancel();
    },
  );
  return controller.stream;
}

class FollowedSources(
  final WorkspaceState state, {
  required final void Function() changed,
  required final void Function(Object error) failed,
}) {
  final _followed = <BridgeResource, StreamSubscription<BridgeChange>>{};

  void sync(
    List<BridgeResource> resources, {
    List<BridgeChange> drawnFrom = const [],
  }) {
    final wanted = resources.toSet();
    for (final gone in [
      for (final followed in _followed.keys)
        if (!wanted.contains(followed)) followed,
    ]) {
      _end(gone);
    }
    for (final resource in wanted) {
      if (_followed.containsKey(resource)) continue;
      _started(resource);
      final drawn = drawnFrom.where((from) => from.resource == resource);
      final seq = drawn.firstOrNull?.seq;
      var standing = true;
      _followed[resource] = follow(state.workspace, resource).listen((change) {
        final known = standing && (seq == null || change.seq == seq);
        standing = false;
        if (!known) changed();
      }, onError: failed);
    }
  }

  void _started(BridgeResource resource) {
    if (resource.kind == .source) state.sourceFiles.follow(resource.block!);
    if (resource.kind == .today) state.newDay.follow();
  }

  void _end(BridgeResource resource) {
    unawaited(_followed.remove(resource)!.cancel());
    if (resource.kind == .source) state.sourceFiles.leave(resource.block!);
    if (resource.kind == .today) state.newDay.leave();
  }

  void dispose() => [..._followed.keys].forEach(_end);
}
