import 'dart:convert';
import 'dart:io';
import 'package:flutter/widgets.dart';
import 'app_lab_trial.dart';

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  final pipe = await Socket.connect(InternetAddress.loopbackIPv4, 43454);
  final act = await measurement();
  pipe.writeln('ready');
  await for (final line in pipe.cast<List<int>>().transform(utf8.decoder).transform(const LineSplitter())) {
    try {
      final job = jsonDecode(line) as Map<String, Object?>;
      if (!const {'open', 'close', 'state', 'size', 'width', 'scroll', 'dark', 'semantics', 'focus', 'endRenderer', 'prepare', 'history', 'profiles'}.contains(job['do'])) {
        throw 'Unknown measurement';
      }
      final result = await act(job);
      pipe.writeln(jsonEncode({'answer': result}));
    } on Object catch (error) {
      pipe.writeln(jsonEncode({'error': error.toString()}));
    }
  }
  exit(0);
}
