import 'dart:async';

import 'package:flutter/foundation.dart';

import '../rust/api/automation.dart';
import '../rust/api/workspace.dart';
import '../rust/third_party/liquid_core.dart';
import '../session/session_state.dart';
import 'follow.dart';
import 'row_agents.dart';
import 'workspace_state.dart';

bool goesWith(BridgeStart start, BridgeStart other) =>
    start.id == other.id ||
    start.together != null &&
        start.together == other.together &&
        start.state == other.state &&
        start.thread == other.thread &&
        start.over == other.over;

int threadsOf(Iterable<BridgeStart> starts) =>
    {for (final start in starts) start.together ?? start.id}.length;

int threadsFor(BridgeAssign to, int rows) =>
    to.thread?.together ?? false ? (rows / mostRowsTogether()).ceil() : rows;

class SharedThreads(
  final WorkspaceState _workspace,
  final SessionState _session,
) {
  final _tables = <String, StreamSubscription<BridgeChange>>{};
  final _untold = <(String, String)>{};
  var _working = <(String, String)>{};
  Timer? _later;
  var _looking = false;
  var _again = false;
  var _disposed = false;

  void look({bool again = false}) {
    final working = {
      for (final listed in _session.recent.value)
        if (listed.thread.running) (listed.environment, listed.thread.id),
    };
    if (!again && setEquals(working, _working)) return;
    _working = working;
    unawaited(_look());
  }

  void dispose() {
    _disposed = true;
    _later?.cancel();
    _follow(const {});
  }

  Future<void> _look() async {
    _again = true;
    if (_looking) return;
    _looking = true;
    try {
      while (_again && !_disposed) {
        _again = false;
        final read = await _workspace.workspace.sharedThreads(
          threads: [
            for (final (host, thread) in _working)
              BridgeThreadPlace(host: host, thread: thread),
          ],
        );
        if (_disposed) return;
        _follow(read.tables.toSet());
        await _tellAll(read.takenOut);
      }
    } on Object catch (error) {
      if (!_disposed) {
        _workspace.report(
          'Liquid could not read which rows were taken out: $error',
        );
      }
    } finally {
      _looking = false;
    }
  }

  Future<void> _tellAll(List<TakenOut> out) async {
    _later?.cancel();
    final failed = <(String, String)>{};
    for (final taken in out) {
      if (_disposed) return;
      final thread = (taken.host, taken.thread);
      try {
        await _tell(taken);
      } on Object catch (error) {
        failed.add(thread);
        if (_disposed || _untold.contains(thread)) continue;
        _workspace.report(
          'Liquid could not tell the thread which rows were taken out and '
          'tries again: $error',
        );
      }
    }
    _untold
      ..clear()
      ..addAll(failed);
    if (_disposed || failed.isEmpty) return;
    _later = Timer(RowAgents.again, () => unawaited(_look()));
  }

  void _follow(Set<String> tables) {
    for (final gone in {..._tables.keys}.difference(tables)) {
      unawaited(_tables.remove(gone)!.cancel());
    }
    for (final table in tables) {
      _tables[table] ??= follow(
        _workspace.workspace,
        BridgeResource(kind: .table, block: table),
      ).listen((_) => unawaited(_look()), onError: _workspace.readFailed);
    }
  }

  Future<void> _tell(TakenOut taken) async {
    final listed = _session.recent.value
        .where(
          (listed) =>
              listed.environment == taken.host &&
              listed.thread.id == taken.thread,
        )
        .firstOrNull;
    if (listed == null || !listed.thread.running) return;
    final session = await listed.host.open(listed.root, taken.thread);
    try {
      final turns = await session.turns();
      if (!turns.any((turn) => turn.status == .running)) return;
      await session.send(taken.message, steer: true);
    } finally {
      session.close();
    }
    await _workspace.workspace.forgetTakenOut(
      host: taken.host,
      thread: taken.thread,
      rows: taken.rows,
    );
  }
}
