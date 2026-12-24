import 'dart:async';
import 'dart:io';

import 'workspace_state.dart';

class SourceFiles(final WorkspaceState _state) {
  final _readers = <String, int>{};
  final _paths = <String, String>{};
  final _watched = <String, String>{};
  final _folders = <String, StreamSubscription<String>>{};
  final _settling = <String, Timer>{};
  final _again = <String, Timer>{};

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
      _forgetPath(source);
      if (path != null) _paths[source] = path;
      _watch();
    } on Object catch (error) {
      if (!_state.closed) _state.readFailed(error);
    }
  }

  static String _standing(String path) {
    var folder = File(path).parent;
    while (!folder.existsSync() && folder.path != folder.parent.path) {
      folder = folder.parent;
    }
    return folder.path;
  }

  void _watch() {
    for (final MapEntry(key: source, value: path) in _paths.entries) {
      final folder = _standing(path);
      final before = _watched[source];
      _watched[source] = folder;
      if (before != null && before != folder) _changed(source);
    }
    final read = _watched.values.toSet();
    _folders.removeWhere((folder, watched) {
      if (read.contains(folder)) return false;
      unawaited(watched.cancel());
      return true;
    });
    _again.removeWhere((folder, again) {
      if (read.contains(folder)) return false;
      again.cancel();
      return true;
    });
    for (final folder in read) {
      void ended() {
        _folders.remove(folder);
        if (!Directory(folder).existsSync()) return _watch();
        _again[folder] ??= Timer(const Duration(milliseconds: 200), () {
          _watch();
          for (final MapEntry(key: source, value: watched)
              in _watched.entries) {
            if (watched == folder) _changed(source);
          }
        });
      }

      _folders[folder] ??= SourcePlatform.watchFolder(folder).listen(
        (path) => _happened(folder, path),
        onError: (_) => ended(),
        onDone: ended,
      );
    }
  }

  void _happened(String folder, String path) {
    _again.remove(folder)?.cancel();
    var moved = path == folder;
    for (final MapEntry(key: source, value: read) in _paths.entries) {
      if (read == path) _changed(source);
      moved |= _watched[source] == folder && File(read).parent.path != folder;
    }
    if (moved) _watch();
  }

  void _changed(String source) {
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

  void dispose() {
    [..._readers.keys].forEach(_forget);
    _watch();
  }

  void _forget(String source) {
    _readers.remove(source);
    _forgetPath(source);
    _settling.remove(source)?.cancel();
  }

  void _forgetPath(String source) {
    _paths.remove(source);
    _watched.remove(source);
  }
}
