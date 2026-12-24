import 'dart:async';
import 'dart:io';

import 'workspace_state.dart';

class SourceFiles(final WorkspaceState _state) {
  final _readers = <String, int>{};
  final _paths = <String, String>{};
  final _folders = <String, StreamSubscription<String>>{};
  final _settling = <String, Timer>{};

  void follow(String source) {
    final readers = _readers.update(
      source,
      (held) => held + 1,
      ifAbsent: () => 1,
    );
    if (readers == 1) unawaited(find(source));
  }

  void leave(String source) {
    if (!_readers.containsKey(source)) return;
    if (_readers.update(source, (held) => held - 1) > 0) return;
    _forget(source);
    _watch();
  }

  Future<void> find(String source) async {
    if (!_readers.containsKey(source)) return;
    try {
      final path = await _state.workspace.sourcePath(sourceId: source);
      if (!_readers.containsKey(source)) return;
      path == null ? _paths.remove(source) : _paths[source] = path;
      _watch();
    } on Object catch (error) {
      if (!_state.closed) _state.readFailed(error);
    }
  }

  void _watch() {
    final read = {for (final path in _paths.values) File(path).parent.path};
    _folders.removeWhere((folder, watched) {
      if (read.contains(folder)) return false;
      unawaited(watched.cancel());
      return true;
    });
    for (final folder in read) {
      void ended() => _folders.remove(folder);
      _folders[folder] ??= SourcePlatform.watchFolder(
        folder,
      ).listen(_changed, onError: (_) => ended(), onDone: ended);
    }
  }

  void _changed(String path) {
    for (final MapEntry(key: source, value: read) in _paths.entries) {
      if (read != path) continue;
      _settling[source]?.cancel();
      _settling[source] = Timer(const Duration(milliseconds: 200), () async {
        _settling.remove(source);
        try {
          await _state.workspace.sourceChanged(sourceId: source);
        } on Object catch (error) {
          if (!_state.closed) _state.readFailed(error);
        }
      });
    }
  }

  void dispose() {
    [..._readers.keys].forEach(_forget);
    _watch();
  }

  void _forget(String source) {
    _readers.remove(source);
    _paths.remove(source);
    _settling.remove(source)?.cancel();
  }
}
