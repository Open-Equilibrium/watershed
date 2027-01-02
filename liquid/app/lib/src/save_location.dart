import 'dart:io';

import 'package:file_selector/file_selector.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';

import 'file_mode.dart';

Future<String?> chooseSaveLocation(String name) async {
  if (defaultTargetPlatform == .linux) {
    return const MethodChannel('liquid/window')
        .invokeMethod<String>('saveLocation', name);
  }
  return (await getSaveLocation(suggestedName: name))?.path;
}

class IncompleteExport(final Object cause, final Map<String, String?> changed)
    implements Exception {
  @override
  String toString() => [
    'Liquid could not finish the export. $cause',
    for (final entry in changed.entries)
      if (entry.value case final copy?)
        'Could not restore “${entry.key}”. The previous file is at “$copy”.'
      else
        'Could not remove the new file “${entry.key}”.',
  ].join('\n');
}

Future<void> saveBytes(String path, Uint8List bytes) async {
  await saveFiles({path: () => bytes}, folder: File(path).parent);
}

typedef _Stamp = (int, int, DateTime, DateTime);

Future<_Stamp?> _stamp(String path) async {
  final type = await FileSystemEntity.type(path, followLinks: false);
  if (type == .notFound) return null;
  if (type == .file) {
    final stat = await File(path).stat();
    if (stat.type == .file) {
      return (stat.mode, stat.size, stat.modified, stat.changed);
    }
  }
  throw FileSystemException('Cannot replace this path', path);
}

Future<bool> saveFiles(
  Map<String, Uint8List Function()> contents, {
  required Directory folder,
  bool Function(String, String) link = hardLink,
  Future<bool> Function()? replace,
}) async {
  final backups = contents.length > 1 || replace != null;
  final created = <Directory>[];
  final prior = <String, _Stamp>{};
  final staged = <String, Directory>{};
  final linked = <String>{};
  String? copying;
  final written = <String, _Stamp?>{};
  var done = false;

  Future<void> check(Directory parent, {bool create = false}) async {
    if (!await folder.exists()) {
      throw FileSystemException('Missing folder', folder.path);
    }
    final parents = <Directory>[];
    while (parent.path != folder.path) {
      if (parent.path == parent.parent.path ||
          RegExp(r'[/\\]\.\.?$').hasMatch(parent.path)) {
        throw FileSystemException('Invalid export path', parent.path);
      }
      parents.add(parent);
      parent = parent.parent;
    }
    for (final dir in parents.reversed) {
      final type = await FileSystemEntity.type(dir.path, followLinks: false);
      if (type == .directory) continue;
      if (type == .link) throw FileSystemException('Linked folder', dir.path);
      if (!create) return;
      if (type != .notFound) {
        throw FileSystemException('Invalid folder', dir.path);
      }
      await createExportFolder(dir);
      created.add(dir);
    }
  }

  try {
    for (final path in contents.keys) {
      await check(File(path).parent);
      final before = await _stamp(path);
      if (before == null) continue;
      prior[path] = before;
      if (backups) {
        final dir = staged[path] = await folder.createTemp('.liquid-');
        final backup = await File(path).copy('${dir.path}/old');
        if (Platform.isLinux || Platform.isMacOS) {
          setFileMode(backup, before.$1 & 0x1ff);
        }
      }
    }
    if (replace != null && prior.isNotEmpty && !await replace()) return false;
    for (final entry in contents.entries) {
      final path = entry.key;
      await check(File(path).parent, create: true);
      final dir = staged[path] ??= await folder.createTemp('.liquid-');
      final next = await File('${dir.path}/new')
          .writeAsBytes(entry.value(), flush: true);
      if (prior[path] case final before?) {
        if (Platform.isLinux || Platform.isMacOS) {
          setFileMode(next, before.$1 & 0x1ff);
        }
        if (contents.length > 1 && link(next.path, '${dir.path}/written')) {
          linked.add(path);
        }
      }
    }
    for (final path in contents.keys) {
      final dir = staged[path]!;
      await check(File(path).parent);
      final next = File('${dir.path}/new');
      if (prior[path] case final before?) {
        final file = File(path);
        if (await _stamp(path) != before ||
            backups && !await _same(file, File('${dir.path}/old'))) {
          throw FileSystemException('File changed during export', path);
        }
        await (await file.open(mode: FileMode.append)).close();
        await check(File(path).parent);
        if (await _stamp(path) != before) {
          throw FileSystemException('File changed during export', path);
        }
        await next.rename(path);
      } else if (link(next.path, path)) {
        linked.add(path);
      } else {
        final file = await File(path).create(exclusive: true);
        copying = path;
        written[path] = null;
        try {
          await _copy(next, file);
        } finally {
          written[path] = await _stamp(path);
        }
        copying = null;
        continue;
      }
      if (contents.length > 1) {
        written[path] = null;
        written[path] = await _stamp(path);
      }
    }
    done = true;
    return true;
  } on Object catch (error) {
    final changed = <String, String?>{};
    for (final path in written.keys.toList().reversed) {
      final dir = staged[path]!.path;
      final backup = prior.containsKey(path) ? '$dir/old' : null;
      try {
        await check(File(path).parent);
        final installed = backup == null ? '$dir/new' : '$dir/written';
        if (written[path] == null ||
            await _stamp(path) != written[path] ||
            linked.contains(path) &&
                !await FileSystemEntity.identical(path, installed) ||
            !await _matches(File(path), contents[path]!, copying == path) ||
            await _stamp(path) != written[path]) {
          throw FileSystemException('File changed after export', path);
        }
        if (backup == null) {
          await File(path).delete();
        } else {
          await File(backup).rename(path);
        }
      } on Object {
        changed[path] = backup;
        if (backup != null) staged.remove(path);
      }
    }
    if (changed.isNotEmpty) throw IncompleteExport(error, changed);
    rethrow;
  } finally {
    for (final dir in staged.values) {
      try {
        await dir.delete(recursive: true);
      } on FileSystemException {
        continue;
      }
    }
    if (!done) {
      for (final dir in created.reversed) {
        try {
          await check(dir);
          await dir.delete();
        } on FileSystemException {
          continue;
        }
      }
    }
  }
}

Future<void> _copy(File from, File to) async {
  final out = await to.open(mode: FileMode.writeOnlyAppend);
  try {
    await for (final part in from.openRead()) {
      await out.writeFrom(part);
    }
    await out.flush();
  } finally {
    await out.close();
  }
}

Future<bool> _matches(
  File file,
  Uint8List Function() contents,
  bool partial,
) async {
  final expected = contents();
  final bytes = await file.readAsBytes();
  return listEquals(
    bytes,
    partial && bytes.length < expected.length
        ? Uint8List.sublistView(expected, 0, bytes.length)
        : expected,
  );
}

Future<bool> _same(File file, File backup) async {
  final old = await backup.open();
  try {
    await for (final bytes in file.openRead()) {
      if (!listEquals(bytes, await old.read(bytes.length))) return false;
    }
    return await old.readByte() == -1;
  } finally {
    await old.close();
  }
}
