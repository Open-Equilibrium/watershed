import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:liquid/src/workspace/render/render_link.dart';

final class LabWorkspace extends RenderLink {
  LabWorkspace._(this._server)
    : super(
        _server.stdout.transform(utf8.decoder).transform(const LineSplitter()),
        _server.stdin.writeln,
      );

  final Process _server;
  final frames = <int>[];
  final active = Stopwatch()..start();
  Map<String, Object?> style = const {};
  Completer<void> answered = Completer();

  static Future<LabWorkspace> start(String folder) async {
    final program = Platform.environment['APP_LAB']!;
    final server = await Process.start(program, ['serve', folder]);
    server.stderr.transform(utf8.decoder).listen(stderr.write);
    return LabWorkspace._(server);
  }

  void stop() => _server.kill();

  @override
  void heard(String line) {
    active.reset();
    super.heard(line);
    final text = (jsonDecode(line) as Map<String, Object?>)['text']! as String;
    if (text.startsWith('{"canvas":')) {
      final frame = jsonDecode(text) as Map<String, Object?>;
      if (frame['canvas'] case final int canvas) frames.add(canvas);
    }
    if (!answered.isCompleted) answered.complete();
  }

  @override
  Future<void> sendAppEvent({
    required int view,
    required int handlerId,
    required String value,
  }) {
    if (handlerId == 0 && value.startsWith('{"op":"style"')) {
      style = jsonDecode(value) as Map<String, Object?>;
    }
    active.reset();
    return super.sendAppEvent(view: view, handlerId: handlerId, value: value);
  }
}
