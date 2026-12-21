import 'dart:io';

import 'package:flutter/foundation.dart';

import '../random_hex.dart';

typedef StashedFile = ({String name, bool image});

@immutable
class StashedPrompt {
  const StashedPrompt({
    required this.id,
    required this.stashedMs,
    required this.prompt,
    this.files = const [],
  });

  final String id;
  final int stashedMs;
  final String prompt;
  final List<StashedFile> files;
}

abstract interface class StashFiles {
  Future<void> write(String id, List<Uint8List> files);
  Future<List<Uint8List>> read(String id, int count);
  Future<void> delete(String id);
}

class _StashMemory implements StashFiles {
  final _kept = <String, List<Uint8List>>{};

  @override
  Future<void> write(String id, List<Uint8List> files) async =>
      _kept[id] = files;

  @override
  Future<List<Uint8List>> read(String id, int count) async => _kept[id]!;

  @override
  Future<void> delete(String id) async => _kept.remove(id);
}

class StashFolder implements StashFiles {
  StashFolder(this.path);

  final String path;

  File _file(String id, int index) => File('$path/$id/$index');

  @override
  Future<void> write(String id, List<Uint8List> files) async {
    await Directory('$path/$id').create(recursive: true);
    for (final (index, bytes) in files.indexed) {
      await _file(id, index).writeAsBytes(bytes, flush: true);
    }
  }

  @override
  Future<List<Uint8List>> read(String id, int count) => Future.wait([
    for (var index = 0; index < count; index++) _file(id, index).readAsBytes(),
  ]);

  @override
  Future<void> delete(String id) async {
    final folder = Directory('$path/$id');
    if (await folder.exists()) await folder.delete(recursive: true);
  }
}

class PromptStash extends ValueNotifier<List<StashedPrompt>> {
  PromptStash() : super(const []);

  static const most = 100;
  static const _mostLetters = 2 * 1024 * 1024;
  static const savedBytes = 16 * 1024 * 1024;
  static final _id = RegExp(r'^[0-9a-f]{32}$');

  StashFiles files = _StashMemory();
  Future<void> Function(Map<String, Object?> json)? saveTo;

  bool get full => value.length >= most;

  Future<StashedPrompt> add(
    String prompt,
    List<({StashedFile file, Uint8List bytes})> attached,
    DateTime now,
  ) async {
    final letters = value.fold(prompt.length, (n, e) => n + e.prompt.length);
    if (letters > _mostLetters) {
      throw StateError('it is too long for the stash.');
    }
    final entry = StashedPrompt(
      id: randomHex(16),
      stashedMs: now.millisecondsSinceEpoch,
      prompt: prompt,
      files: [for (final each in attached) each.file],
    );
    if (attached.isNotEmpty) {
      try {
        await files.write(entry.id, [for (final each in attached) each.bytes]);
      } on Object {
        await delete(entry);
        rethrow;
      }
    }
    _set([entry, ...value]);
    return entry;
  }

  Future<List<({String name, Uint8List bytes})>> read(
    StashedPrompt entry,
  ) async {
    if (entry.files.isEmpty) return const [];
    final bytes = await files.read(entry.id, entry.files.length);
    return [
      for (final (index, file) in entry.files.indexed)
        (name: file.name, bytes: bytes[index]),
    ];
  }

  bool take(StashedPrompt entry) {
    if (!value.contains(entry)) return false;
    _set([
      for (final kept in value)
        if (kept != entry) kept,
    ]);
    return true;
  }

  Future<void> delete(StashedPrompt entry) async {
    if (entry.files.isEmpty) return;
    try {
      await files.delete(entry.id);
    } on FileSystemException catch (_) {}
  }

  void _set(List<StashedPrompt> next) {
    value = next;
    saveTo?.call(toJson());
  }

  Map<String, Object?> toJson() => {
    'prompts': [
      for (final entry in value)
        {
          'id': entry.id,
          'stashedMs': entry.stashedMs,
          'prompt': entry.prompt,
          'files': [
            for (final file in entry.files)
              {'name': file.name, 'image': file.image},
          ],
        },
    ],
  };

  void restore(Map<String, Object?>? json) {
    final saved = json?['prompts'];
    if (saved is! List) return;
    value = [
      for (final entry in saved)
        if (entry
            case {
              'id': final String id,
              'stashedMs': final int stashedMs,
              'prompt': final String prompt,
              'files': final List<Object?> files,
            }
            when _id.hasMatch(id))
          StashedPrompt(
            id: id,
            stashedMs: stashedMs,
            prompt: prompt,
            files: [
              for (final file in files)
                if (file case {
                  'name': final String name,
                  'image': final bool image,
                })
                  (name: name, image: image),
            ],
          ),
    ];
  }
}

final promptStash = PromptStash();
