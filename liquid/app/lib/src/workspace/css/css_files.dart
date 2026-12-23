import 'dart:convert';
import 'dart:io';
import 'dart:math' as math;
import 'dart:typed_data';

import 'package:file_selector/file_selector.dart';

import '../app_address.dart' show pressLife;
import '../app_view.dart';
import 'css_box.dart';
import 'css_events.dart';
import 'css_file_types.dart';
import 'css_kinds.dart';
import 'css_limits.dart';
import 'css_value.dart';

typedef FileDialog = Future<List<XFile>> Function(
  List<XTypeGroup> types, {
  required bool many,
});

FileDialog fileDialog = (types, {required many}) async => many
    ? openFiles(acceptedTypeGroups: types)
    : [?await openFile(acceptedTypeGroups: types)];

final class GivenFile extends XFile {
  GivenFile(super.path, this.bytes);

  final Uint8List bytes;
  final given = DateTime.now();
}

typedef _Held = ({XFile file, int size, DateTime changed});

final class CssFiles {
  CssFiles({required this.app, required this.events});

  final AppView app;
  final CssEvents events;
  final _held = <int, _Held>{};
  final _sources = <String, int>{};
  static var _asking = false;
  DateTime? _pressed;
  Object? _reading;
  var _life = 0;
  var _next = 0;

  static bool get asking => _asking;

  void pressed(Box box) {
    final opens = box.chain.any((up) => up.isFile || up.tag == 'label');
    _pressed = opens && !box.chain.any((up) => up.inert)
        ? DateTime.now()
        : null;
  }

  void release() {
    _life++;
    _held.clear();
    _sources.clear();
    _pressed = null;
    _reading = null;
  }

  Future<void> choose(
    Object? field, {
    required bool many,
    required String accept,
  }) async {
    final pressed = _pressed;
    _pressed = null;
    if (pressed == null || _asking) return;
    if (DateTime.now().difference(pressed) > pressLife) return;
    final life = _life;
    _asking = true;
    final List<XFile> chosen;
    try {
      chosen = await fileDialog(typesOf(accept), many: many);
    } on Object {
      if (life == _life) app.refused('Liquid cannot open the file dialog.');
      return;
    } finally {
      _asking = false;
    }
    final files = await _checked(chosen);
    if (life != _life) return;
    if (files case (:final notice?, files: _)) app.refused(notice);
    events.send([
      CssStep(
        'onFiles',
        null,
        value: {
          'field': field,
          'files': [for (final file in files.files) _shown(file)],
        },
      ),
    ]);
  }

  Json _shown(_Held file) {
    final id = ++_next;
    _held[id] = file;
    final path = file.file.path;
    final name = path.substring(path.lastIndexOf('/') + 1);
    return {
      'id': id,
      'source': _sources.putIfAbsent(path, () => _sources.length),
      'name': name,
      'size': file.size,
      'type': typeOf(name),
      'modified': file.changed.millisecondsSinceEpoch,
    };
  }

  static Future<({List<_Held> files, String? notice})> _checked(
    List<XFile> chosen,
  ) async {
    if (chosen.length > maxFiles) {
      return _refused('An App takes up to $maxFiles files at a time.');
    }
    final files = <_Held>[];
    for (final file in chosen) {
      final name = file.path.substring(file.path.lastIndexOf('/') + 1);
      final held = await _stat(file);
      if (held == null) return _refused('“$name” is not a file to read.');
      if (held.size > maxFileBytes) {
        return _refused(
          '“$name” is larger than ${maxFileBytes >> 20} MB, '
          'the most an App takes.',
        );
      }
      files.add(held);
    }
    return (files: files, notice: null);
  }

  static ({List<_Held> files, String? notice}) _refused(String notice) =>
      (files: const [], notice: notice);

  static Future<_Held?> _stat(XFile file) async {
    if (file case GivenFile(:final bytes, :final given)) {
      return (file: file, size: bytes.length, changed: given);
    }
    final stat = await FileStat.stat(file.path);
    if (stat.type != FileSystemEntityType.file) return null;
    return (file: file, size: stat.size, changed: stat.modified);
  }

  Future<void> read(Object? wanted) async {
    if (same(wanted, _reading)) return;
    _reading = wanted;
    if (wanted is! List) return;
    final [_, id as int, from as int] = wanted;
    final life = _life;
    final part = await _part(_held[id], from);
    if (life != _life) return;
    app.send(0, {
      'op': 'read',
      'read': wanted,
      if (part != null) ...{
        'data': base64Encode(part.bytes),
        'more': part.more,
      },
      'ran': app.ran,
    });
  }

  static Future<({List<int> bytes, bool more})?> _part(
    _Held? held,
    int from,
  ) async {
    if (held == null || from > held.size) return null;
    try {
      final wanted = math.min(filePart, held.size - from);
      if (held.file case GivenFile(:final bytes)) {
        final part = Uint8List.sublistView(bytes, from, from + wanted);
        return (bytes: part, more: from + wanted < held.size);
      }
      if (await _stat(held.file) != held) return null;
      final file = await File(held.file.path).open();
      try {
        await file.setPosition(from);
        final bytes = await file.read(wanted);
        if (bytes.length != wanted) return null;
        return (bytes: bytes, more: from + wanted < held.size);
      } finally {
        await file.close();
      }
    } on FileSystemException {
      return null;
    }
  }
}
