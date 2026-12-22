import 'dart:async';

import '../session/session_state.dart';
import 'thread_list.dart';
import 'threads_section.dart';

void Function() planNextThread(SessionState state) {
  final left = state.thread;
  final listed = sidebarThreads(state);
  final at = listed.indexWhere(state.isOpenThread);
  final after = at < 0 ? const <HostThread>[] : listed.sublist(at + 1);
  bool open(HostThread listed) =>
      !listed.thread.placement.settled &&
      !isSnoozed(listed.thread.placement, state.clock());
  final planned = after.where(open).toList();
  return () {
    for (final next in planned) {
      final now = state.recent.value
          .where(
            (listed) =>
                listed.host == next.host && listed.thread.id == next.thread.id,
          )
          .firstOrNull;
      if (now != null && open(now)) {
        unawaited(state.openListed(now));
        return;
      }
    }
    state.newSession(start: (address: left.address, root: left.root));
  };
}
