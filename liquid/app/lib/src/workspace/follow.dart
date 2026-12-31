import 'dart:async';
import 'dart:math' as math;

import '../rust/api/replica.dart';
import '../rust/api/workspace.dart';
import 'workspace_state.dart';
import '../owns.dart';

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

class SeenChanges() {
  int? _announced;
  int? _shown;

  int? get announced => _announced;

  bool get shown => _shown != null;

  bool get current => switch (_shown) {
    final shown? => (_announced ?? 0) <= shown,
    null => false,
  };

  void heard(int seq) => _announced = seq;

  void shows(int? announced) => _shown = math.max(_shown ?? 0, announced ?? 0);

  void forget() => _shown = null;

  void wrote(BridgeApplied answer) {
    if (_shown case final shown? when answer.action.isNotEmpty) {
      _shown = shown + 1;
    }
  }
}

class FollowedSources(
  final WorkspaceState state, {
  required final void Function() changed,
  required final void Function(Object error) failed,
}) implements Owned {
  final _followed = <BridgeResource, StreamSubscription<BridgeChange>>{};

  Timer? _minute;

  void _tick() {
    const minute = Duration.millisecondsPerMinute;
    final left = minute - DateTime.now().millisecondsSinceEpoch % minute;
    _minute = Timer(Duration(milliseconds: left), () {
      _tick();
      changed();
    });
  }

  void sync(
    List<BridgeResource> resources, {
    List<BridgeChange> drawnFrom = const [],
  }) {
    final wanted = resources.toSet();
    if (wanted.remove(const BridgeResource(kind: .minute))) {
      wanted.remove(const BridgeResource(kind: .today));
      if (_minute == null) _tick();
    } else {
      _minute?.cancel();
      _minute = null;
    }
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

  @override
  void dispose() {
    _minute?.cancel();
    [..._followed.keys].forEach(_end);
  }
}
