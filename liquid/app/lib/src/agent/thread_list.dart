import '../rust/third_party/meta_harness_core/thread_placement.dart';
import '../session/session_state.dart';

List<HostThread> visibleThreads(SessionState state) {
  final sidebar = state.sidebar.value;
  return [
    for (final listed in unscopedThreads(state))
      if (sidebar.shows((address: listed.address, root: listed.root))) listed,
  ];
}

List<HostThread> unscopedThreads(SessionState state) {
  return [
    for (final listed in state.recent.value)
      if (!listed.thread.archived &&
          !listed.thread.signals.child &&
          !state.agents.ownsThread(listed))
        listed,
  ];
}

enum ThreadSection() {
  pinned,
  working,
  active,
  snoozed,
  settled,
}

class const ThreadList({
  required final List<HostThread> pinned,
  required final List<HostThread> working,
  required final List<HostThread> active,
  required final List<HostThread> snoozed,
  required final List<HostThread> settled,
}) {
  List<HostThread> get ordered => [
    ...pinned,
    ...active,
    ...working,
    ...snoozed,
    ...settled,
  ];
}

bool isSnoozed(Placement placement, DateTime now) =>
    (placement.snoozedUntilMs ?? 0) > now.millisecondsSinceEpoch &&
    !placement.raisedHand;

ThreadList partitionThreads(Iterable<HostThread> threads, DateTime now) {
  final pinned = <HostThread>[];
  final working = <HostThread>[];
  final active = <HostThread>[];
  final snoozed = <HostThread>[];
  final settled = <HostThread>[];
  for (final listed in threads) {
    final placement = listed.thread.placement;
    if (isSnoozed(placement, now)) {
      snoozed.add(listed);
    } else if (placement.settled) {
      settled.add(listed);
    } else if (placement.pinned) {
      pinned.add(listed);
    } else if (placement.working) {
      working.add(listed);
    } else {
      active.add(listed);
    }
  }
  return ThreadList(
    pinned: [
      ..._sorted(
        pinned.where((listed) => listed.thread.placement.pinOrderKey != null),
        (placement) => placement.pinOrderKey!,
      ),
      ..._sorted(
        pinned.where((listed) => listed.thread.placement.pinOrderKey == null),
        (placement) => placement.createdMs ?? 0,
        newest: true,
      ),
    ],
    working: _sorted(working, (p) => p.sentMs ?? 0, newest: true),
    active: _sorted(active, (p) => p.activeOrderKey),
    snoozed: _sorted(snoozed, (p) => p.snoozedUntilMs ?? 0),
    settled: _sorted(settled, (p) => p.settledMs ?? 0, newest: true),
  );
}

List<HostThread> _sorted(
  Iterable<HostThread> rows,
  Comparable<Object> Function(Placement placement) key, {
  bool newest = false,
}) => [...rows]
  ..sort((a, b) {
    final order = key(a.thread.placement).compareTo(key(b.thread.placement));
    return order == 0
        ? a.thread.id.compareTo(b.thread.id)
        : newest
        ? -order
        : order;
  });
