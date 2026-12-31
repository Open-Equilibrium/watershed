import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:liquid/src/workspace/render/render_link.dart';

final class LabWorkspace._(final Process _server) extends RenderLink {
  this
    : super(
        _server.stdout.transform(utf8.decoder).transform(const LineSplitter()),
        _server.stdin.writeln,
      );

  final frames = <int>[];
  final active = Stopwatch()..start();
  Map<String, Object?> style = const {};
  Completer<void> heardAgain = Completer();
  int turns = 0;

  static Future<LabWorkspace> start(String folder, {bool page = false}) async {
    final program = Platform.environment['APP_LAB']!;
    final server = await Process.start(program, [
      'serve',
      folder,
    ], environment: page ? {'LIQUID_TRIAL_PAGE': '1'} : null);
    server.stderr.transform(utf8.decoder).listen(stderr.write);
    return ._(server);
  }

  void stop() => _server.kill();

  int get pid => _server.pid;
  final sizes = <int>[];

  @override
  void heard(String line) {
    active.reset();
    sizes.add(line.length);
    super.heard(line);
    final said = jsonDecode(line) as Map<String, Object?>;
    final text = said['text']! as String;
    if (said['kind'] != 'fonts' && said['kind'] != 'picture') turns++;
    if (text.startsWith('{"canvas":')) {
      final frame = jsonDecode(text) as Map<String, Object?>;
      if (frame['canvas'] case final int canvas) frames.add(canvas);
    }
    if (!heardAgain.isCompleted) heardAgain.complete();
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
    turns++;
    active.reset();
    return super.sendAppEvent(view: view, handlerId: handlerId, value: value);
  }
}
