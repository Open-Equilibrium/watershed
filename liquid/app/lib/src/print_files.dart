import 'dart:ffi';
import 'dart:io';

import 'package:ffi/ffi.dart';

import 'random_hex.dart';

class PrintFiles(final Directory folder) {
  static PrintFiles? current;

  factory PrintFiles.linux(String home) =>
      PrintFiles(Directory('$home/Liquid Print'));

  static final _name = RegExp(r'^page-([0-9a-f]{32})-[a-zA-Z0-9]+$');

  Iterable<Directory> get _roots => [
    folder,
    Directory('${folder.path} (Temporary)'),
  ];

  static Future<FileSystemEntityType> _type(FileSystemEntity item) =>
      FileSystemEntity.type(item.path, followLinks: false);

  Future<Directory> _prepare() async {
    for (final root in _roots) {
      final type = await _type(root);
      if (type == .link) break;
      if (type == .notFound) {
        await root.create(recursive: true);
      } else if (type != .directory) {
        continue;
      }
      if (await root.list(followLinks: false).isEmpty) {
        await _protect(root, 0x1c0);
      } else if ((await root.stat()).mode & 63 != 0) {
        continue;
      }
      return root;
    }
    throw const FileSystemException('Invalid print folder.');
  }

  static final _chmod = Platform.isMacOS
      ? DynamicLibrary.process().lookupFunction<
          Int Function(Pointer<Utf8>, Uint16),
          int Function(Pointer<Utf8>, int)
        >('chmod')
      : DynamicLibrary.process().lookupFunction<
          Int Function(Pointer<Utf8>, Uint32),
          int Function(Pointer<Utf8>, int)
        >('chmod');

  Future<void> _protect(FileSystemEntity item, int mode) async {
    final code = using(
      (arena) => _chmod(item.path.toNativeUtf8(allocator: arena), mode),
    );
    if (code != 0 || (await item.stat()).mode & 63 != 0) {
      throw const FileSystemException('Cannot protect the print copy.');
    }
  }

  Future<File> write(String html) => writeParts(Stream.value(html));

  Future<File> writeParts(Stream<String> parts) async {
    final root = await _prepare();
    final id = randomHex(16);
    final copy = await root.createTemp('page-$id-');
    final file = File('${copy.path}/page-$id.html');
    try {
      await _protect(copy, 0x1c0);
      await file.create(exclusive: true);
      await _protect(file, 0x180);
      final output = await file.open(mode: FileMode.writeOnly);
      try {
        await for (final part in parts) {
          await output.writeString(part);
        }
        await output.flush();
      } finally {
        await output.close();
      }
      return file;
    } on Object {
      await discard(file);
      rethrow;
    }
  }

  static Future<void> _removeEmpty(Directory dir) async {
    if (await _type(dir) == .directory &&
        await dir.list(followLinks: false).isEmpty) {
      await dir.delete();
    }
  }

  static Future<void> _removeCopy(Directory copy) async {
    final name = copy.path.split(Platform.pathSeparator).last;
    final id = _name.firstMatch(name)?[1];
    if (id == null || await _type(copy) != .directory) return;
    final file = File('${copy.path}/page-$id.html');
    if (await _type(file) == .file) await file.delete();
    await _removeEmpty(copy);
  }

  static Future<void> discard(File file) async {
    final root = file.parent.parent;
    if (await _type(root) != .directory) return;
    await _removeCopy(file.parent);
    await _removeEmpty(root);
  }

  Future<void> clear() async {
    for (final root in _roots) {
      if (await _type(root) != .directory) continue;
      await for (final item in root.list(followLinks: false)) {
        if (item is Directory) await _removeCopy(item);
      }
      await _removeEmpty(root);
    }
  }
}
