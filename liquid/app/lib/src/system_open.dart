import 'dart:io';

import 'package:flutter/foundation.dart';

@visibleForTesting
Future<ProcessResult> Function(String program, List<String> arguments)
runOpener = Process.run;

Future<ProcessResult> systemOpen(String target) =>
    runOpener(Platform.isMacOS ? 'open' : 'xdg-open', [target]);
