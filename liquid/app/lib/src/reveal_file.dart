import 'dart:io';

import 'package:flutter/services.dart';

import 'system_open.dart' show runProgram;

abstract final class SystemOpener() {
  static Future<ProcessResult> Function(String program, List<String> arguments)
  run = runProgram;
}

String get revealLabel =>
    Platform.isMacOS ? 'Show in Finder' : 'Show in file manager';

String get keyStoreName => Platform.isMacOS ? 'keychain' : 'system keyring';

Future<String?> runOpener((String, List<String>) command) async {
  try {
    final result = await SystemOpener.run(command.$1, command.$2);
    return result.exitCode == 0 ? null : '${result.stderr}';
  } on ProcessException catch (error) {
    return error.message;
  }
}

Future<String?> revealFile(String path) async {
  if (Platform.isLinux) {
    final selected = await const MethodChannel('liquid/window')
        .invokeMethod<bool>('showFile', path)
        .catchError((Object _) => false);
    if (selected ?? false) return null;
  }
  return runOpener(switch (Platform.operatingSystem) {
    'macos' => ('open', ['-R', path]),
    'windows' => ('explorer', ['/select,$path']),
    _ => ('xdg-open', [File(path).parent.path]),
  });
}
