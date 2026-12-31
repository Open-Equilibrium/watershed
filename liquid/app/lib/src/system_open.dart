import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';

Future<ProcessResult> runProgram(String program, List<String> arguments) async {
  if (!Platform.isLinux) return Process.run(program, arguments);
  if (program != 'xdg-open') throw UnsupportedError(program);
  try {
    final result = await const MethodChannel('liquid/window')
        .invokeListMethod<Object>('open', arguments.single);
    return ProcessResult(0, result![0] as int, '', result[1] as String);
  } on PlatformException catch (error) {
    throw ProcessException(program, arguments, error.message ?? error.code);
  }
}

@visibleForTesting
Future<ProcessResult> Function(String program, List<String> arguments)
runOpener = runProgram;

Future<ProcessResult> systemOpen(String target) =>
    runOpener(Platform.isMacOS ? 'open' : 'xdg-open', [target]);
