import 'same_content.dart';
import 'workspace_state.dart';

List<E> changed<E>(List<E> now, int of, int at, E Function(E? now)? change) =>
    now.length != of
    ? now
    : [
        ...now.take(at),
        ?change?.call(now.elementAtOrNull(at)),
        ...now.skip(at + 1),
      ];

class SetupQueue {
  SetupQueue(this.seen);

  Object? seen;
  Object? shown;
  Future<void> done = Future.value();
  int waiting = 0;
  int refusals = 0;
}

class PendingSetup<T> {
  PendingSetup(this._state, this._id, this._accepted, this._seen, [this._read]);

  final WorkspaceState _state;
  final String _id;
  final T _accepted;
  final Object? _seen;
  final Future<T> Function()? _read;

  T get value {
    final queue = _state.setups[_id];
    if (queue == null) return _accepted;
    if (!identical(queue.seen, _seen)) {
      queue.seen = _seen;
      if (queue.waiting == 0) {
        _state.setups.remove(_id);
        return _accepted;
      }
    }
    return queue.shown as T;
  }

  Future<void> edit(
    T Function(T now) change,
    Future<void> Function(T next) write,
  ) {
    final base = value;
    final next = change(base);
    if (sameContent(next, base)) return Future.value();
    final queue = _state.setups.putIfAbsent(_id, () => SetupQueue(_seen));
    final refusals = queue.refusals;
    Future<void> save() async {
      if (refusals != queue.refusals) throw 'dropped';
      var stored = base;
      try {
        if (_read case final read?) stored = await read();
        if (!sameContent(stored, base)) throw 'it changed in the meantime';
        await write(next);
      } on Object catch (error) {
        queue.shown = stored;
        queue.refusals++;
        const more = '. Changes made after it were dropped too';
        _state.report(
          'Liquid did not save this change: $error${queue.waiting > 1 ? more : ''}',
        );
        rethrow;
      }
    }

    queue.shown = next;
    queue.waiting++;
    final run = queue.done
        .then((_) => save())
        .whenComplete(() => queue.waiting--);
    queue.done = _state.track(run.then((_) {}, onError: (Object _) {}));
    return run;
  }
}
