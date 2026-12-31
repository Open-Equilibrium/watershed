import 'dart:async';
import 'dart:io';
import 'dart:math';

import 'package:flutter/foundation.dart';

import '../comment_draft.dart';
import '../rust/api/replica.dart';
import '../settings_file.dart';
import 'workspace_state.dart';

typedef WorkspaceEntry = ({String dir, String name, String icon});

typedef WorkspaceOpened = ({
  WorkspaceState? state,
  String? problem,
  BridgeUnopened? unopened,
});

typedef WorkspaceOpener = Future<WorkspaceOpened> Function(String dir);

const newWorkspaceName = 'New Workspace';

final _folder = RegExp(r'^Workspace(-[0-9a-f]{32})?$');

class Workspaces._(
  final String root,
  final SettingsFile? _file,
  final WorkspaceOpener _open,
  var List<WorkspaceEntry> _entries,
) extends ChangeNotifier {
  List<WorkspaceEntry> get entries => .unmodifiable(_entries);

  int _at = 0;
  int get at => _at;

  final _drafts = <String, Map<String, CommentDraft>>{};
  WorkspaceState? _current;
  WorkspaceState? get current => _current;

  bool _switching = false;
  bool get switching => _switching;

  int _shells = 0;
  Completer<void>? _vacated;

  void shellMounted() => _shells++;

  void shellUnmounted() {
    if (--_shells == 0) _vacated?.complete();
  }

  String? _problem;
  String? get problem => _problem;

  BridgeUnopened? _unopened;
  BridgeUnopened? get unopened => _unopened;

  Future<void> _work = Future.value();

  static Future<Workspaces> load(
    String root,
    WorkspaceOpener open, {
    SettingsFile? file,
  }) async {
    final json = await file?.load();
    final entries = _listIn(json);
    final known = {for (final entry in entries) entry.dir};
    if (file != null) {
      final found = <String>[];
      try {
        await for (final folder in Directory(root).list(followLinks: false)) {
          if (folder is! Directory) continue;
          final dir = folder.uri.pathSegments.reversed.elementAt(1);
          if (_folder.hasMatch(dir) &&
              !known.contains(dir) &&
              await _recoverable(folder.path, file.unread)) {
            found.add(dir);
          }
        }
      } on FileSystemException catch (error) {
        if (error is! PathNotFoundException) {
          file.told?.call('Could not list Workspaces: ${error.message}');
        }
      }
      for (final dir in found..sort()) {
        entries.add((dir: dir, name: '', icon: ''));
      }
    }
    if (entries.isEmpty) entries.add((dir: 'Workspace', name: '', icon: ''));
    final opened = json?['open'];
    final at = entries.indexWhere((entry) => entry.dir == opened);
    final workspaces = Workspaces._(root, file, open, entries);
    workspaces._listed = known;
    await workspaces._openAt(at < 0 ? 0 : at, save: json == null);
    return workspaces;
  }

  static List<WorkspaceEntry> _listIn(Map<String, Object?>? json) {
    final dirs = <String>{};
    return [
      if (json?['list'] case final List<Object?> list)
        for (final item in list)
          if (item
              case {
                'dir': final String dir,
                'name': final String name,
                'icon': final String icon,
              }
              when _folder.hasMatch(dir) && dirs.add(dir))
            (dir: dir, name: name, icon: icon),
    ];
  }

  static Future<bool> _recoverable(String path, bool unread) async {
    Future<FileSystemEntityType> type(String name) =>
        FileSystemEntity.type('$path/replica.$name', followLinks: false);
    try {
      for (final name in ['db', 'keyname']) {
        final kind = await type(name);
        if (unread && name == 'db' && kind == .notFound) continue;
        if (kind != .file || await File('$path/replica.$name').length() == 0) {
          return false;
        }
      }
      return await type('creating') == .notFound &&
          await type('deleting') == .notFound;
    } on FileSystemException {
      return false;
    }
  }

  Future<void> switchTo(int index) => _queued(() async {
    if (index == _at || index < 0 || index >= _entries.length) return;
    if (!await _mayClose(() => switchTo(index))) return;
    await _close();
    await _openAt(index);
  });

  Future<void>? _creating;

  Future<void> create([String name = newWorkspaceName]) =>
      _creating ??= _queued(() async {
        if (!await _mayClose(() => create(name))) return;
        final dir = 'Workspace-${newId()}';
        _entries = [..._entries, (dir: dir, name: name, icon: '')];
        await _close();
        await _openAt(_entries.length - 1);
        final state = _current;
        if (state != null) {
          try {
            await state.renameWorkspace(name);
          } on Object catch (_) {}
        }
      }).whenComplete(() => _creating = null);

  Future<bool> _mayClose(Future<void> Function() again) async =>
      await _current?.mayClose(() => unawaited(again())) ?? true;

  Future<void> _queued(Future<void> Function() step) {
    final next = _work.then((_) => step());
    _work = next.then<void>((_) {}, onError: (Object _) {});
    return next;
  }

  Future<void> _openAt(int index, {bool save = true}) async {
    final dir = _entries[index].dir;
    final opened = await _open('$root/$dir');
    _at = index;
    _current = opened.state;
    _current?.commentDrafts = _drafts.putIfAbsent(dir, () => {});
    _problem = opened.problem;
    _unopened = opened.unopened;
    _switching = false;
    _current?.named.addListener(_named);
    notifyListeners();
    if (save) _save();
    if (_current?.named.value case (:final name, :final icon)
        when name.isNotEmpty || icon.isNotEmpty) {
      _named();
    }
  }

  Future<void> tryAgain() => _queued(() async {
    if (_unopened != null) await _openAt(_at);
  });

  Future<void> chooseMissingFile() => _queued(() async {
    if (_unopened?.why != .missing) return;
    final files = await SourcePlatform.pick();
    if (files.isEmpty) return;
    try {
      await LiquidWorkspace.adoptFile(
        dir: '$root/${_entries[_at].dir}',
        file: files.first,
      );
    } on Object catch (error) {
      _problem = 'The file was not taken as this Workspace’s: $error';
      notifyListeners();
      return;
    }
    await _openAt(_at);
  });

  Future<void> deleteOlder(String dir) => _queued(() async {
    final why = _unopened?.why;
    if (_entries[_at].dir != dir || why != .older && why != .deleting) return;
    try {
      await LiquidWorkspace.deleteOlder(dir: '$root/$dir');
    } on Object catch (error) {
      await _openAt(_at);
      _problem = 'Could not delete this Workspace: $error';
      notifyListeners();
      return;
    }
    await _close();
    _drafts.remove(dir);
    _entries = [
      for (final entry in _entries)
        if (entry.dir != dir) entry,
    ];
    if (_entries.isEmpty) {
      _entries = [(dir: 'Workspace-${newId()}', name: '', icon: '')];
    }
    await _openAt(_at = min(_at, _entries.length - 1));
    if (!await _saving) return;
    try {
      for (final name in ['replica.deleting', 'replica.lock']) {
        await File('$root/$dir/$name').delete();
      }
      await Directory('$root/$dir').delete();
    } on FileSystemException catch (_) {}
  });

  Future<void> _close() async {
    final state = _current;
    state?.named.removeListener(_named);
    _current = null;
    _switching = true;
    _vacated = _shells == 0 ? null : Completer<void>();
    notifyListeners();
    await _vacated?.future;
    _vacated = null;
    if (state == null) return;
    await state.drain();
    await state.dispose();
    state.workspace.dispose();
  }

  void _named() {
    final named = _current?.named.value;
    if (named == null) return;
    final entry = _entries[_at];
    if (entry.name == named.name && entry.icon == named.icon) return;
    _entries = [
      for (final (index, shown) in _entries.indexed)
        index == _at
            ? (dir: shown.dir, name: named.name, icon: named.icon)
            : shown,
    ];
    notifyListeners();
    _save();
  }

  Set<String> _listed = const {};

  Future<bool> _saving = Future.value(true);

  @visibleForTesting
  Future<void> get saved => _saving;

  void _save() {
    final file = _file;
    if (file == null) return;
    final (entries, open) = (_entries, _entries[_at].dir);
    _saving = _saving
        .then((_) async {
          final kept = await file.kept();
          final list = mergedList(
            entries,
            kept == null ? null : _listIn(kept),
            _listed,
            (entry) => entry.dir,
          );
          await file.save({
            'open': open,
            'list': [
              for (final (:dir, :name, :icon) in list)
                {'dir': dir, 'name': name, 'icon': icon},
            ],
          });
          _listed = {for (final entry in entries) entry.dir};
        })
        .then(
          (_) => true,
          onError: (Object error) {
            file.told?.call(notSaved('the list of Workspaces', error));
            return false;
          },
        );
  }
}
