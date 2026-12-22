import '../rust/api/session.dart';
import '../session/session_state.dart';

List<HostThread> visibleThreads(SessionState state) {
  final sidebar = state.sidebar.value;
  return [
    for (final listed in unscopedThreads(state))
      if (sidebar.shows((address: listed.address, root: listed.root))) listed,
  ];
}

List<HostThread> unscopedThreads(SessionState state) {
  final agentThreads = state.agents.threads;
  return [
    for (final listed in state.recent.value)
      if (!listed.thread.archived &&
          !listed.thread.signals.child &&
          !agentThreads.contains((listed.host, listed.thread.id)))
        listed,
  ];
}

enum ThreadSection { pinned, working, active, snoozed, settled }

class ThreadList {
  const ThreadList({
    required this.pinned,
    required this.working,
    required this.active,
    required this.snoozed,
    required this.settled,
  });

  final List<HostThread> pinned;
  final List<HostThread> working;
  final List<HostThread> active;
  final List<HostThread> snoozed;
  final List<HostThread> settled;

  List<HostThread> get ordered => [
    ...pinned,
    ...active,
    ...working,
    ...snoozed,
    ...settled,
  ];
}

bool isSnoozed(BridgeThreadPlacement placement, DateTime now) =>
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
    pinned: _pinnedOrder(pinned),
    working: _newestFirst(working, (p) => p.sentMs),
    active: [...active]
      ..sort((a, b) {
        final byKey = a.thread.placement.activeOrderKey.compareTo(
          b.thread.placement.activeOrderKey,
        );
        return byKey != 0 ? byKey : a.thread.id.compareTo(b.thread.id);
      }),
    snoozed: _ascending(snoozed, (p) => p.snoozedUntilMs),
    settled: _newestFirst(settled, (p) => p.settledMs),
  );
}

List<HostThread> _pinnedOrder(List<HostThread> rows) {
  final keyed =
      rows.where((r) => r.thread.placement.pinOrderKey != null).toList()
        ..sort((a, b) {
          final byKey = a.thread.placement.pinOrderKey!.compareTo(
            b.thread.placement.pinOrderKey!,
          );
          return byKey != 0 ? byKey : a.thread.id.compareTo(b.thread.id);
        });
  final unkeyed = _newestFirst(
    rows.where((r) => r.thread.placement.pinOrderKey == null).toList(),
    (p) => p.createdMs,
  );
  return [...keyed, ...unkeyed];
}

List<HostThread> _newestFirst(
  List<HostThread> rows,
  int? Function(BridgeThreadPlacement) of,
) => _sorted(rows, of, descending: true);

List<HostThread> _ascending(
  List<HostThread> rows,
  int? Function(BridgeThreadPlacement) of,
) => _sorted(rows, of, descending: false);

List<HostThread> _sorted(
  List<HostThread> rows,
  int? Function(BridgeThreadPlacement) of, {
  required bool descending,
}) {
  int at(HostThread row) => of(row.thread.placement) ?? 0;
  return [...rows]..sort((a, b) {
    final byTime = descending ? at(b).compareTo(at(a)) : at(a).compareTo(at(b));
    return byTime != 0 ? byTime : a.thread.id.compareTo(b.thread.id);
  });
}
