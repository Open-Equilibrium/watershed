import 'dart:io';

abstract final class SystemOpener() {
  static Future<ProcessResult> Function(String program, List<String> arguments)
  run = Process.run;
}

String get revealLabel =>
    Platform.isMacOS ? 'Show in Finder' : 'Show in file manager';

Future<String?> runOpener((String, List<String>) command) async {
  try {
    final result = await SystemOpener.run(command.$1, command.$2);
    return result.exitCode == 0 ? null : '${result.stderr}';
  } on ProcessException catch (error) {
    return error.message;
  }
}

Future<String?> revealFile(String path) =>
    runOpener(switch (Platform.operatingSystem) {
      'macos' => ('open', ['-R', path]),
      'windows' => ('explorer', ['/select,$path']),
      _ => ('xdg-open', [File(path).parent.path]),
    });
