import 'workspace_state.dart';

typedef Place = ({String list, int at, int of});

typedef Change<T> = T Function(T now, List<Place> path);

List<E> changed<E>(List<E> items, Place place, E Function(E? now)? change) {
  final (list: _, :at, :of) = place;
  if (items.length != of || at < 0) throw 'it changed in the meantime';
  final next = change?.call(at < of ? items[at] : null);
  return [...items.take(at), ?next, ...items.skip(at + 1)];
}

class PendingSetup<T> {
  PendingSetup(this._state, this._read);

  final WorkspaceState _state;
  final Future<T> Function()? _read;
  final _edits = <(Change<T>, List<Place>, int)>[];
  Future<void> _queue = Future.value();
  late T _accepted;
  Object? _seen;
  (T,)? _base;

  Future<void> get done => _queue;

  T value(T accepted, {Object? from}) {
    _accepted = accepted;
    if (_edits.isEmpty && !identical(from ?? accepted, _seen)) {
      _seen = from ?? accepted;
      _base = null;
    }
    return _edits.fold(_known, (now, edit) {
      try {
        return edit.$1(now, edit.$2);
      } on Object {
        return now;
      }
    });
  }

  T get _known => _base == null ? _accepted : _base!.$1;

  Future<void> edit(
    Change<T> change,
    Future<void> Function(T next) write, {
    List<Place> path = const [],
    bool removes = false,
  }) {
    if (path.isNotEmpty) {
      try {
        change(value(_accepted, from: _seen), path);
      } on Object {
        return _queue;
      }
    }
    final adds = path.isNotEmpty && path.last.at == path.last.of;
    _edits.add((change, [...path], removes ? 1 : (adds ? -1 : 0)));
    final run = _queue.then((_) => _save(write));
    _queue = _state.track(run.then((_) {}, onError: (Object _) {}));
    return run;
  }

  Future<void> _save(Future<void> Function(T next) write) async {
    final (change, path, shift) = _edits.first;
    try {
      final T now, next;
      try {
        now = _read == null ? _known : await _read();
        next = change(now, path);
      } on Object catch (error) {
        _state.report('Liquid did not save this change: $error');
        rethrow;
      }
      _base = (now,);
      if (next != now) await write(next);
      _base = (next,);
    } on Object {
      if (path.isNotEmpty) _refused(path, shift);
      rethrow;
    } finally {
      _edits.removeAt(0);
    }
  }

  void _refused(List<Place> path, int shift) {
    final last = path.length - 1;
    for (final (_, later, _) in _edits.skip(1)) {
      if (later.length <= last || later[last].list != path[last].list) continue;
      if (last > 0 && later.first.at != path.first.at) continue;
      final (:list, :at, :of) = later[last];
      final lost = shift < 0 && at == path[last].at;
      final moved = at < path[last].at ? at : at + shift;
      later[last] = (list: list, at: lost ? -1 : moved, of: of + shift);
    }
  }
}
