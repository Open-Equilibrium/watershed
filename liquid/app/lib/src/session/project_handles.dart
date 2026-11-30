import 'dart:async';

class ProjectHandles<P> {
  ProjectHandles({required this.open, required this.dispose});

  final Future<P> Function(String root) open;
  final Future<void> Function(P handle) dispose;
  final _handles = <String, Future<P>>{};
  final _users = <Future<P>, int>{};
  final _dropped = <Future<P>>{};

  Future<T> use<T>(String root, Future<T> Function(P handle) operation) async {
    final opened = _handles[root] ??= open(root);
    _users[opened] = (_users[opened] ?? 0) + 1;
    try {
      return await operation(await opened);
    } on Object {
      if (identical(_handles[root], opened)) {
        _handles.remove(root);
        _dropped.add(opened);
      }
      rethrow;
    } finally {
      final left = _users[opened]! - 1;
      if (left > 0) {
        _users[opened] = left;
      } else {
        _users.remove(opened);
        if (_dropped.remove(opened)) unawaited(_release(opened));
      }
    }
  }

  Future<void> _release(Future<P> handle) =>
      handle.then(dispose, onError: (Object _) {});

  Future<void> close() async {
    final opened = [..._handles.values, ..._dropped];
    _handles.clear();
    _dropped.clear();
    await Future.wait([for (final handle in opened) _release(handle)]);
  }
}
