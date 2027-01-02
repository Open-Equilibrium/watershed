import 'dart:async';
import 'dart:io';

import 'workspace_state.dart';

class _Reader(
  final String source,
  final Future<void> Function(Set<String>) changed,
) {
  List<String> inside = const [];
  Map<String, String?> folders = {};
  var dirty = <String>{};
  final relative = <String, String>{};
  Timer? settling;
  int look = 0;
}

class SourceFiles(final WorkspaceState _state) {
  final _uses = <String, int>{};
  final _readers = <Object, _Reader>{};
  final _folders = <String, (StreamSubscription<String>, Timer)>{};
  final _again = <String, Timer>{};

  void follow(String source) {
    final uses = _uses.update(source, (held) => held + 1, ifAbsent: () => 1);
    if (uses > 1) return;
    show(source, source, const [
      '',
    ], (_) => _state.workspace.sourceChanged(sourceId: source));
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
    Future<void> Function(Set<String>) changed, {
    String? root,
  }) {
    final reader = _readers[by] ??= _Reader(source, changed);
    reader.inside = inside;
    unawaited(_find(by, reader, root));
  }

  void hide(Object by) {
    final reader = _readers.remove(by);
    if (reader == null) return;
    _state.readSucceeded(reader);
    _state.readSucceeded(reader.changed);
    reader.settling?.cancel();
    _watch();
  }

  void find(String source) {
    for (final MapEntry(key: by, value: reader) in _readers.entries) {
      if (reader.source == source) unawaited(_find(by, reader));
    }
  }

  Future<void> _find(Object by, _Reader reader, [String? root]) async {
    final look = ++reader.look;
    bool current() => _readers[by] == reader && look == reader.look;
    try {
      root ??= await _state.workspace.sourcePath(sourceId: reader.source);
      if (!current()) return;
      final separator = Platform.pathSeparator;
      reader.relative.clear();
      if (root != null) {
        for (final inside in reader.inside) {
          final path = inside.isEmpty
              ? root
              : '$root$separator${inside.replaceAll('/', separator)}';
          reader.relative[path] = inside;
        }
      }
      reader.folders = {
        for (final path in reader.relative.keys) path: reader.folders[path],
      };
      _watch();
      _state.readSucceeded(reader);
    } on Object catch (error) {
      if (current()) _state.readFailedFor(reader, error);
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
      watched.$2.cancel();
      unawaited(watched.$1.cancel());
      return true;
    });
    _again.removeWhere((folder, again) {
      if (read.contains(folder)) return false;
      again.cancel();
      return true;
    });
    for (final folder in read) {
      if (_folders.containsKey(folder)) continue;
      void refresh() {
        for (final reader in _readers.values) {
          if (reader.folders.containsValue(folder)) _changed(reader);
        }
      }

      void ended() {
        _folders.remove(folder)?.$2.cancel();
        if (!Directory(folder).existsSync()) return _watch();
        _again[folder] ??= Timer(const Duration(milliseconds: 200), () {
          _watch();
          refresh();
        });
      }

      final watched = SourcePlatform.watchFolder(folder).listen(
        (path) => _happened(folder, path),
        onError: (_) => ended(),
        onDone: ended,
      );
      _folders[folder] = (watched, Timer(const Duration(seconds: 2), refresh));
    }
  }

  void _happened(String folder, String path) {
    _again.remove(folder)?.cancel();
    final inside = '$folder${Platform.pathSeparator}';
    var moved = path == folder;
    if (moved) {
      _folders.removeWhere((below, watched) {
        if (!below.startsWith(inside)) return false;
        watched.$2.cancel();
        unawaited(watched.$1.cancel());
        return true;
      });
    }
    final parent = File(path).parent.path;
    final rules =
        path.split(Platform.pathSeparator).last.toLowerCase() == '.gitignore';
    for (final reader in _readers.values) {
      for (final MapEntry(key: read, value: watched)
          in reader.folders.entries) {
        if (read == path ||
            path == folder && (watched?.startsWith(inside) ?? false)) {
          _changed(reader);
        } else if (read == folder || read == parent) {
          _changed(reader, rules ? null : reader.relative[read]);
        }
        moved |=
            watched == folder &&
            read != folder &&
            (read == path || File(read).parent.path != folder);
      }
    }
    if (moved) _watch();
  }

  void _changed(_Reader reader, [String? inside]) {
    if (inside == null) {
      reader.dirty.addAll(reader.inside);
    } else {
      reader.dirty.add(inside);
    }
    reader.settling?.cancel();
    reader.settling = Timer(const Duration(milliseconds: 200), () async {
      try {
        final dirty = reader.dirty;
        reader.dirty = {};
        await reader.changed(dirty);
        _state.readSucceeded(reader.changed);
      } on Object catch (error) {
        if (_readers.containsValue(reader)) {
          _state.readFailedFor(reader.changed, error);
        }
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
