import 'dart:async';
import 'dart:io';
import 'dart:math';

import 'package:flutter/foundation.dart';

import '../agent/tabs/open_tabs.dart' show TabVisits;
import '../comment_draft.dart';
import '../reveal_file.dart';
import '../rust/api/replica.dart';
import '../settings_file.dart';
import 'web/web_engine.dart';
import 'workspace_state.dart';

typedef WorkspaceEntry = ({String dir, String name, String icon});

typedef WorkspaceOpened = ({
  WorkspaceState? state,
  String? problem,
  BridgeUnopened? unopened,
});

typedef WorkspaceOpener = Future<WorkspaceOpened> Function(
  String dir,
  bool create,
);

const newWorkspaceName = 'New Workspace';

final _folder = RegExp(r'^Workspace(-[0-9a-f]{32})?$');

final _trash = RegExp(r'^Trash-([0-9]+)-(Workspace(?:-[0-9a-f]{32})?)$');

extension DeletedWorkspace on WorkspaceEntry {
  String get original => _trash.firstMatch(dir)![2]!;
  int get deletedAt => int.parse(_trash.firstMatch(dir)![1]!);
}

class Workspaces._(
  final String root,
  final SettingsFile? _file,
  final WorkspaceOpener _open,
  var List<WorkspaceEntry> _entries,
) extends ChangeNotifier {
  List<WorkspaceEntry> get entries => .unmodifiable(_entries);

  final _trashed = <WorkspaceEntry>[];
  List<WorkspaceEntry> get trashed => .unmodifiable(_trashed);
  WorkspaceEntry? get selected => _entries.elementAtOrNull(_at);

  int _at = 0;
  int get at => _at;

  PageDrafts? _drafts;
  WorkspaceState? _current;
  WorkspaceState? get current => _current;

  bool _switching = false;
  bool get switching => _switching;

  final _shells = <Future<bool> Function()>{};
  Completer<void>? _vacated;

  void shellMounted(Future<bool> Function() mayClose) => _shells.add(mayClose);

  void shellUnmounted(Future<bool> Function() mayClose) {
    if (_shells.remove(mayClose) && _shells.isEmpty) _vacated?.complete();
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
    PageDrafts? drafts,
  }) async {
    final json = await file?.load();
    final known = {for (final entry in _listIn(json)) entry.dir: entry};
    final entries = <WorkspaceEntry>[];
    final found = <String>{};
    if (file != null) {
      try {
        await for (final folder in Directory(root).list(followLinks: false)) {
          if (folder is! Directory) continue;
          final dir = folder.uri.pathSegments.reversed.elementAt(1);
          if (_trash.hasMatch(dir) || _folder.hasMatch(dir)) {
            found.add(dir);
          }
        }
      } on FileSystemException catch (error) {
        if (error is! PathNotFoundException) {
          file.told?.call('Could not list Workspaces: ${error.message}');
        }
      }
    }
    final deleted = <WorkspaceEntry>[];
    for (final dir in found.where(_trash.hasMatch)) {
      final match = _trash.firstMatch(dir)!;
      final time = int.tryParse(match[1]!);
      if (time == null || time > 8640000000000000) continue;
      final entry = known[dir] ?? known[match[2]];
      deleted.add((dir: dir, name: entry?.name ?? '', icon: entry?.icon ?? ''));
    }
    for (final entry in known.values) {
      if (_folder.hasMatch(entry.dir)) {
        if (found.contains(entry.dir) ||
            !deleted.any((gone) => gone.original == entry.dir)) {
          entries.add(entry);
        }
      } else if (!found.contains(entry.dir) &&
          found.contains(entry.original) &&
          !known.containsKey(entry.original)) {
        entries.add((dir: entry.original, name: entry.name, icon: entry.icon));
      }
    }
    for (final dir in found.where(_folder.hasMatch).toList()..sort()) {
      if (!entries.any((e) => e.dir == dir) &&
          await _recoverable('$root/$dir', file!.unread)) {
        entries.add((dir: dir, name: '', icon: ''));
      }
    }
    final first = entries.isEmpty && deleted.isEmpty && json?['list'] == null;
    if (first) {
      entries.add((dir: 'Workspace', name: '', icon: ''));
    }
    final opened = json?['open'];
    final at = entries.indexWhere((entry) => entry.dir == opened);
    final workspaces = Workspaces._(root, file, open, entries);
    workspaces._listed = known;
    workspaces._drafts = drafts;
    workspaces._trashed.addAll(
      deleted..sort((a, b) => b.deletedAt.compareTo(a.deletedAt)),
    );
    if (first &&
        json == null &&
        file?.unread != true &&
        (!found.contains('Workspace') ||
            !await File('$root/Workspace/replica.db').exists() ||
            await File('$root/Workspace/replica.creating').exists())) {
      workspaces._new.add('Workspace');
    }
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
              when (_folder.hasMatch(dir) || _trash.hasMatch(dir)) &&
                  dirs.add(dir))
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

  Future<void> _delete(
    String path, {
    bool older = false,
    bool resume = false,
  }) async {
    Future<BridgeCleanup?> step(BridgeCleanup? removed) => older
        ? LiquidWorkspace.deleteOlder(dir: path, removed: removed)
        : LiquidWorkspace.deleteTrashedWorkspace(
            dir: path,
            resume: resume,
            removed: removed,
          );
    if (await step(null) case final pending?) {
      if (pending.store case final store?) {
        await WebEngine.call('remove', {'store': store});
      }
      await _drafts?.forget(pending.workspace);
      if (await step(pending) != null) {
        throw StateError('The Workspace changed.');
      }
    }
  }

  Future<void>? _recovery;

  Future<void> recover() => _recovery ??= _recover();

  Future<void> _recover() async {
    for (final entry in [..._trashed]) {
      if (await _finishDeletion(entry) && _trashed.remove(entry)) {
        notifyListeners();
        _save();
      }
    }
  }

  Future<bool> _finishDeletion(WorkspaceEntry entry) async {
    final path = '$root/${entry.dir}';
    try {
      final folder = Directory(path);
      final names = await folder
          .list(followLinks: false)
          .map((file) => file.path)
          .toSet();
      if (names.isEmpty && _listed.containsKey(entry.dir)) {
        await folder.delete();
      } else if (names.contains('$path/replica.deleting') &&
          !names.contains('$path/replica.db')) {
        await _delete(path, resume: true);
      } else {
        return false;
      }
      return true;
    } on Object {
      return false;
    }
  }

  Future<void> switchTo(int index) => _queued(() async {
    if (index == _at || index < 0 || index >= _entries.length) return;
    if (!await _mayClose(() => switchTo(index))) return;
    await _close();
    await _openAt(await _deletedElsewhere(_entries[index]) ? _at : index);
  });

  void _removeEntry(int at) {
    final dir = _entries[at].dir;
    _entries = [..._entries]..removeAt(at);
    _visits.remove(dir);
    _expanded.remove(dir);
  }

  Future<bool> _deletedElsewhere(WorkspaceEntry entry) async {
    await _saving;
    final kept = await _file?.kept();
    if (kept == null) return false;
    final list = _listIn(kept);
    final at = _entries.indexOf(entry);
    for (final saved in list) {
      if (saved.dir != entry.dir) continue;
      if (_new.remove(entry.dir)) {
        _entries[at] = saved;
        _listed[entry.dir] = saved;
      }
      return false;
    }
    if (!_listed.containsKey(entry.dir)) return false;
    _removeEntry(at);
    _at = max(0, min(at < _at ? _at - 1 : _at, _entries.length - 1));
    _trashed.insertAll(
      0,
      list.where((e) => _trash.hasMatch(e.dir) && e.original == entry.dir),
    );
    _file?.told?.call('Another open Liquid deleted this Workspace.');
    notifyListeners();
    return true;
  }

  Future<void> _openNear() async {
    _at = max(0, min(_at, _entries.length - 1));
    while (selected != null && await _deletedElsewhere(selected!)) {}
    await _openAt(_at);
  }

  final _new = <String>{};
  Future<void>? _creating;

  void _addNew(String name) {
    final dir = 'Workspace-${newId()}';
    _new.add(dir);
    _entries = [..._entries, (dir: dir, name: name, icon: '')];
  }

  Future<void> create([String name = newWorkspaceName]) =>
      _creating ??= _queued(() async {
        if (!await _mayClose(() => create(name))) return;
        _addNew(name);
        await _close();
        await _openAt(_entries.length - 1);
      }).whenComplete(() => _creating = null);

  Future<bool> _mayClose(Future<void> Function() again) async {
    if (!(await _current?.mayClose(() => unawaited(again())) ?? true)) {
      return false;
    }
    for (final mayClose in [..._shells]) {
      if (!await mayClose()) return false;
    }
    return true;
  }

  Future<void> _queued(Future<void> Function() step) {
    final next = _work.then((_) => step());
    _work = next.then<void>((_) {}, onError: (Object _) {});
    return next;
  }

  final _visits = <String, TabVisits>{};
  TabVisits? get visits =>
      selected == null ? null : _visits[selected!.dir] ??= {};

  final _expanded = <String, Map<String, Set<String>>>{};

  Future<void> _openAt(int index, {bool save = true}) async {
    if (_entries.isEmpty) {
      _at = 0;
      _problem = null;
      _unopened = null;
      _switching = false;
      notifyListeners();
      _save();
      return;
    }
    final dir = _entries[index].dir;
    final path = '$root/$dir';
    final opened = await _open(path, _new.contains(dir));
    _at = index;
    _current = opened.state;
    if (_current case final state?) {
      final name = _entries[index].name;
      if (_new.remove(dir) && name.isNotEmpty) {
        if (state.workspace.wasCreated()) {
          try {
            await state.renameWorkspace(name);
          } on Object catch (_) {}
        } else {
          _entries[index] = (dir: dir, name: '', icon: '');
        }
      }
      state.unfolded.addAll(_expanded.remove(dir) ?? const {});
      if (_drafts case final drafts?) {
        state.commentDrafts = drafts.of(await state.workspace.localId());
        state.finishing.add(() => state.track(state.saveDrafts(drafts)));
      }
    }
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
    if (_unopened != null) await _openNear();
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

  Future<void> moveToTrash(String dir) => _queued(() async {
    final entry = selected;
    if (entry == null || entry.dir != dir || _current == null) return;
    if (!await _mayClose(() => moveToTrash(dir))) return;
    final gone = 'Trash-${DateTime.now().millisecondsSinceEpoch}-$dir';
    try {
      await _close(
        move: (workspace) =>
            workspace.trashWorkspace(from: '$root/$dir', to: '$root/$gone'),
      );
    } on Object {
      if (!await Directory('$root/$gone').exists() ||
          await Directory('$root/$dir').exists()) {
        await _openAt(_at);
        rethrow;
      }
    }
    _removeEntry(_at);
    _trashed.insert(0, (dir: gone, name: entry.name, icon: entry.icon));
    await _openNear();
  });

  Future<void> restore(WorkspaceEntry entry) => _queued(() async {
    if (!_trashed.contains(entry)) return;
    final dir = entry.original;
    if (_entries.any((e) => e.dir == dir)) {
      throw StateError('The Workspace folder is in use.');
    }
    if (!await _mayClose(() => restore(entry))) return;
    await LiquidWorkspace.restoreWorkspace(
      from: '$root/${entry.dir}',
      to: '$root/$dir',
    );
    _trashed.remove(entry);
    await _close();
    _entries.add((dir: dir, name: entry.name, icon: entry.icon));
    await _openAt(_entries.length - 1);
  });

  Future<bool> keyUnavailable(WorkspaceEntry entry) =>
      workspaceTrashKeyUnavailable(dir: '$root/${entry.dir}');

  Future<void> showFolder(WorkspaceEntry entry) async {
    final path = '$root/${entry.dir}';
    if (!_trashed.contains(entry) ||
        await FileSystemEntity.type(root, followLinks: false) != .directory ||
        await FileSystemEntity.type(path, followLinks: false) != .directory) {
      throw StateError('The Workspace folder has changed.');
    }
    if (await revealFile(path) case final error?) throw StateError(error);
  }

  Future<void> deleteForGood(WorkspaceEntry entry) => _queued(() async {
    if (!_trashed.contains(entry)) return;
    await _delete('$root/${entry.dir}');
    _trashed.remove(entry);
    notifyListeners();
    _save();
  });

  Future<void> deleteOlder(String dir) => _queued(() async {
    final why = _unopened?.why;
    if (_entries[_at].dir != dir || why != .older && why != .deleting) return;
    try {
      await _delete('$root/$dir', older: true);
    } on Object catch (error) {
      await _openAt(_at);
      _problem = 'Could not delete this Workspace: $error';
      notifyListeners();
      return;
    }
    await _close();
    _removeEntry(_at);
    if (_entries.isEmpty) _addNew('');
    await _openNear();
    if (!await _saving) return;
    try {
      for (final name in ['replica.deleting', 'replica.lock']) {
        await File('$root/$dir/$name').delete();
      }
      await Directory('$root/$dir').delete();
    } on FileSystemException catch (_) {}
  });

  Future<void> _close({Future<void> Function(LiquidWorkspace)? move}) async {
    final state = _current;
    if (state != null && selected != null) {
      _expanded[selected!.dir] = state.unfolded;
    }
    state?.named.removeListener(_named);
    _current = null;
    _switching = true;
    _vacated = _shells.isEmpty ? null : Completer<void>();
    notifyListeners();
    await _vacated?.future;
    _vacated = null;
    if (state == null) return;
    await state.drain();
    await state.dispose();
    try {
      await move?.call(state.workspace);
    } finally {
      state.workspace.dispose();
    }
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

  Map<String, WorkspaceEntry> _listed = const {};

  Future<bool> _saving = Future.value(true);

  @visibleForTesting
  Future<void> get saved => _saving;

  void _save() {
    final file = _file;
    if (file == null) return;
    final entries = [
      for (final entry in _entries)
        if (!_new.contains(entry.dir)) entry,
      ..._trashed,
    ];
    if (_new.isNotEmpty && entries.isEmpty && _listed.isEmpty) return;
    final open = _new.contains(selected?.dir) ? null : selected?.dir;
    _saving = _saving
        .then((_) async {
          final kept = await file.kept();
          final latest = {for (final entry in _listIn(kept)) entry.dir: entry};
          final list = mergedList(
            [
              for (final entry in entries)
                if (entry == _listed[entry.dir])
                  latest[entry.dir] ?? entry
                else
                  entry,
            ],
            kept == null ? null : latest.values,
            _listed.keys.toSet(),
            (entry) => entry.dir,
          );
          await file.save({
            'open': open,
            'list': [
              for (final (:dir, :name, :icon) in list)
                {'dir': dir, 'name': name, 'icon': icon},
            ],
          });
          _listed = {for (final entry in entries) entry.dir: entry};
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
