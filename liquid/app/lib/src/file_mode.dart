import 'dart:ffi';
import 'dart:io';

import 'package:ffi/ffi.dart';

int Function(Pointer<Utf8>, int) _modeCall(String name) => Platform.isMacOS
    ? DynamicLibrary.process().lookupFunction<
        Int Function(Pointer<Utf8>, Uint16),
        int Function(Pointer<Utf8>, int)
      >(name)
    : DynamicLibrary.process().lookupFunction<
        Int Function(Pointer<Utf8>, Uint32),
        int Function(Pointer<Utf8>, int)
      >(name);

final _chmod = _modeCall('chmod');
final _mkdir = _modeCall('mkdir');

Future<void> createExportFolder(Directory dir) async {
  if (Platform.isWindows) {
    await dir.create();
    return;
  }
  final code = using(
    (arena) => _mkdir(dir.path.toNativeUtf8(allocator: arena), 0x1ff),
  );
  if (code != 0) {
    throw FileSystemException('Cannot create export folder', dir.path);
  }
}

void setFileMode(FileSystemEntity item, int mode) {
  final code = using(
    (arena) => _chmod(item.path.toNativeUtf8(allocator: arena), mode),
  );
  if (code != 0) throw FileSystemException('Cannot set permissions', item.path);
}

final _link = DynamicLibrary.process()
    .lookupFunction<
      Int Function(Pointer<Utf8>, Pointer<Utf8>),
      int Function(Pointer<Utf8>, Pointer<Utf8>)
    >('link');

final _windowsLink = DynamicLibrary.open('kernel32.dll')
    .lookupFunction<
      Int32 Function(Pointer<Utf16>, Pointer<Utf16>, Pointer<Void>),
      int Function(Pointer<Utf16>, Pointer<Utf16>, Pointer<Void>)
    >('CreateHardLinkW');

bool hardLink(String from, String to) => using(
  (arena) => Platform.isWindows
      ? _windowsLink(
              to.toNativeUtf16(allocator: arena),
              from.toNativeUtf16(allocator: arena),
              nullptr,
            ) !=
            0
      : _link(
              from.toNativeUtf8(allocator: arena),
              to.toNativeUtf8(allocator: arena),
            ) ==
            0,
);
