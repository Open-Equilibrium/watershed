import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/foundation.dart';

class SettingsFile(
  final File file, [
  final void Function(String problem)? told,
]) {
  static const most = 8 * 1024 * 1024;
  static const _tooLarge = 'it is larger than 8 MB';

  File? _aside;

  bool get unread => _aside != null;

  Future<Map<String, Object?>?> load() async {
    try {
      return await _read();
    } on PathNotFoundException {
      return null;
    } on FileSystemException catch (error) {
      await cannotRead(error.message);
    } on FormatException catch (error) {
      await cannotRead(error.message);
    }
    return null;
  }

  Future<Map<String, Object?>> _read() async {
    if (await file.length() > most) throw const FormatException(_tooLarge);
    return switch (jsonDecode(await file.readAsString())) {
      final Map<String, Object?> json => json,
      _ => throw const FormatException('it holds something else'),
    };
  }

  Future<Map<String, Object?>?> kept() async {
    if (unread) return null;
    try {
      return await _read();
    } on Object {
      return null;
    }
  }

  Future<void> cannotRead(String why) async {
    var aside = File('${file.path}.unread');
    for (var at = 2; await aside.exists(); at++) {
      aside = File('${file.path}.unread-$at');
    }
    _aside = aside;
    told?.call(
      'Could not read ${_name(file)}: $why. Liquid starts without what it '
      'held and keeps it as ${_name(aside)} when it saves these settings '
      'again.',
    );
  }

  static String _name(File file) => file.uri.pathSegments.last;

  Future<T> read<T>(T Function(Map<String, Object?> json) parse) async =>
      parse(await load() ?? const {});

  Future<void> save(Map<String, Object?> json) async {
    final bytes = utf8.encode(jsonEncode(json));
    if (bytes.length > most) throw FileSystemException(_tooLarge, file.path);
    await file.parent.create(recursive: true);
    final pending = File('${file.path}.$pid.${_saves++}.pending');
    try {
      await pending.writeAsBytes(bytes, flush: true);
      if (_aside case final aside?) {
        await file.rename(aside.path);
        _aside = null;
      }
      await pending.rename(file.path);
    } on Object {
      try {
        await pending.delete();
      } on FileSystemException catch (_) {}
      rethrow;
    }
  }

  static var _saves = 0;
}

List<T> mergedList<T>(
  List<T> mine,
  Iterable<T>? kept,
  Set<String> known,
  String Function(T entry) key,
) {
  if (kept == null) return mine;
  final here = {...mine.map(key)};
  final there = {...kept.map(key)};
  return [
    for (final entry in mine)
      if (there.contains(key(entry)) || !known.contains(key(entry))) entry,
    for (final entry in kept)
      if (!here.contains(key(entry)) && !known.contains(key(entry))) entry,
  ];
}

Future<void> deleteSettings(String folder, String name) async {
  try {
    await for (final entry in Directory(folder).list()) {
      if (entry is File &&
          entry.uri.pathSegments.last.startsWith('$name.json')) {
        await entry.delete();
      }
    }
  } on FileSystemException catch (_) {}
}

String notSaved(String what, Object error) =>
    'Could not save $what: '
    '${error is FileSystemException ? error.message : error}';

typedef SaveFailure = ({Object settings, String text});

class SavedSettings<T>(
  super.value,
  final Future<void> Function(T settings)? _save,
  final String _name,
) extends ValueNotifier<T> {
  SavedSettings.inFile(
    T value,
    SettingsFile? file,
    Map<String, Object?> Function(T settings) toJson,
    String name,
  ) : this(
        value,
        file == null ? null : (settings) => file.save(toJson(settings)),
        name,
      );

  Future<void> _saving = Future.value();

  void Function(String? failure)? saveOutcome;

  Future<bool> change(T next) {
    value = next;
    return save();
  }

  @protected
  Future<bool> save() {
    final write = _save;
    if (write == null) return Future.value(true);
    final settings = value;
    final saving = _saving.then((_) async {
      try {
        await write(settings);
        saveOutcome?.call(null);
        return true;
      } on Object catch (error) {
        final failure = notSaved(_name, error);
        saveOutcome?.call(failure);
        problem(failure);
        return false;
      }
    });
    _saving = saving;
    return saving;
  }

  void Function(String problem)? get report => _report;

  set report(void Function(String problem)? report) {
    _report = report;
    if (report == null) return;
    for (final problem in _unreported) {
      report(problem);
    }
    _unreported.clear();
  }

  void Function(String problem)? _report;
  final _unreported = <String>[];

  void problem(String problem) {
    final report = _report;
    if (report == null) {
      _unreported.add(problem);
    } else {
      report(problem);
    }
  }
}
