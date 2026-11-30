import 'dart:async';

class ProjectHandles<P> {
  ProjectHandles({required this.open, required this.dispose});

  final Future<P> Function(String root) open;
  final Future<void> Function(P handle) dispose;
  final _handles = <String, Future<P>>{};
  final _dropped = <Future<P>>[];

  Future<T> use<T>(String root, Future<T> Function(P handle) operation) async {
    final opened = _handles[root] ??= open(root);
    try {
      return await operation(await opened);
    } on Object {
      if (identical(_handles[root], opened)) {
        _handles.remove(root);
        _dropped.add(opened);
      }
      rethrow;
    }
  }

  Future<void> close() async {
    final opened = [..._handles.values, ..._dropped];
    _handles.clear();
    _dropped.clear();
    await Future.wait([
      for (final handle in opened) handle.then(dispose, onError: (Object _) {}),
    ]);
  }
}
