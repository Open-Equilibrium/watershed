import 'package:flutter/foundation.dart';

import 'workspace_state.dart';

class PendingSetup<T> {
  PendingSetup(
    this._state, {
    required this.accepted,
    required this.refused,
    this.read,
  });

  final WorkspaceState _state;
  final T Function() accepted;
  final VoidCallback refused;
  final Future<T?> Function()? read;

  final _waiting = <T Function(T now)>[];
  Future<void> _queue = Future.value();
  (T,)? _saved;
  bool _current = true;

  bool get waiting => _waiting.isNotEmpty;

  Future<void> get done => _queue;

  T get value => _waiting.fold(
    _saved == null ? accepted() : _saved!.$1,
    (now, change) => change(now),
  );

  void accept() {
    _current = true;
    _settle();
  }

  void _settle() {
    if (!waiting && _current) _saved = null;
  }

  Future<void> edit(
    T Function(T now) change,
    Future<void> Function(T next) write,
  ) {
    if (_saved == null) {
      _saved = (accepted(),);
      _current = true;
    }
    _waiting.add(change);
    final run = _queue.then((_) => _save(change, write));
    _queue = _state.track(run.then((_) {}, onError: (Object _) => refused()));
    return run;
  }

  Future<void> _save(
    T Function(T now) change,
    Future<void> Function(T next) write,
  ) async {
    final current = _current;
    try {
      final now = await read?.call() ?? _saved!.$1;
      _saved = (now,);
      final next = change(now);
      if (next != now) {
        _current = false;
        await write(next);
      }
      _saved = (next,);
    } on Object {
      _current |= current;
      rethrow;
    } finally {
      _waiting.removeAt(0);
      _settle();
    }
  }
}

List<T> merged<T>(List<T> now, List<T> before, List<T> after) {
  if (listEquals(now, before)) return after;
  int at(int index) {
    final kept = now.indexOf(before[index]);
    return kept < 0 && now.length == before.length ? index : kept;
  }

  final gone = {
    for (final (index, item) in before.indexed)
      if (!after.contains(item)) at(index),
  }..remove(-1);
  final added = after.where((item) => !before.contains(item));
  final place = gone.firstOrNull ?? now.length;
  return [
    ...now.take(place),
    ...added,
    for (final (index, item) in now.indexed.skip(place))
      if (!gone.contains(index)) item,
  ];
}
