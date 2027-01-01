import 'dart:async';
import 'dart:io';

import 'workspace_state.dart';

class _Reader(final String source, final Future<void> Function() changed) {
  List<String> inside = const [];
  Map<String, String?> folders = {};
  Timer? settling;
}

class SourceFiles(final WorkspaceState _state) {
  final _uses = <String, int>{};
  final _readers = <Object, _Reader>{};
  final _folders = <String, StreamSubscription<String>>{};
  final _again = <String, Timer>{};

  void follow(String source) {
    final uses = _uses.update(source, (held) => held + 1, ifAbsent: () => 1);
    if (uses > 1) return;
    show(source, source, const [
      '',
    ], () => _state.workspace.sourceChanged(sourceId: source));
  }

  void leave(String source) {
    if (!_uses.containsKey(source)) return;
    if (_uses.update(source, (held) => held - 1) > 0) return;
    _uses.remove(source);
    hide(source);
  }

  void show(
    Object by,
    String source,
    List<String> inside,
    Future<void> Function() changed,
  ) {
    final reader = _readers[by] ??= _Reader(source, changed);
    reader.inside = inside;
    unawaited(_find(by, reader));
  }

  void hide(Object by) {
    final reader = _readers.remove(by);
    if (reader == null) return;
    reader.settling?.cancel();
    _watch();
  }

  void find(String source) {
    for (final MapEntry(key: by, value: reader) in _readers.entries) {
      if (reader.source == source) unawaited(_find(by, reader));
    }
  }

  Future<void> _find(Object by, _Reader reader) async {
    try {
      final root = await _state.workspace.sourcePath(sourceId: reader.source);
      if (_readers[by] != reader) return;
      final separator = Platform.pathSeparator;
      final paths = [
        if (root != null)
          for (final inside in reader.inside)
            inside.isEmpty
                ? root
                : '$root$separator${inside.replaceAll('/', separator)}',
      ];
      reader.folders = {for (final path in paths) path: reader.folders[path]};
      _watch();
    } on Object catch (error) {
      if (!_state.closed) _state.readFailed(error);
    }
  }

  static String _standing(String path) {
    var folder = Directory(path);
    while (!folder.existsSync() && folder.path != folder.parent.path) {
      folder = folder.parent;
    }
    return folder.path;
  }

  void _watch() {
    for (final reader in _readers.values) {
      reader.folders.updateAll((path, before) {
        final folder = _standing(path);
        if (before != null && before != folder) _changed(reader);
        return folder;
      });
    }
    final read = {
      for (final reader in _readers.values) ...reader.folders.values.nonNulls,
    };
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
          for (final reader in _readers.values) {
            if (reader.folders.containsValue(folder)) _changed(reader);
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
    final inside = '$folder${Platform.pathSeparator}';
    var moved = path == folder;
    if (moved) {
      _folders.removeWhere((below, watched) {
        if (!below.startsWith(inside)) return false;
        unawaited(watched.cancel());
        return true;
      });
    }
    for (final reader in _readers.values) {
      for (final MapEntry(key: read, value: watched)
          in reader.folders.entries) {
        if (read == path ||
            read == folder ||
            path == folder && (watched?.startsWith(inside) ?? false)) {
          _changed(reader);
        }
        moved |=
            watched == folder &&
            read != folder &&
            (read == path || File(read).parent.path != folder);
      }
    }
    if (moved) _watch();
  }

  void _changed(_Reader reader) {
    reader.settling?.cancel();
    reader.settling = Timer(const Duration(milliseconds: 200), () async {
      try {
        await reader.changed();
      } on Object catch (error) {
        if (!_state.closed) _state.readFailed(error);
      }
    });
  }

  void dispose() {
    for (final reader in _readers.values) {
      reader.settling?.cancel();
    }
    _readers.clear();
    _watch();
  }
}
