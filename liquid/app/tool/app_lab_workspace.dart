import 'dart:async';
import 'dart:collection';
import 'dart:convert';
import 'dart:io';

import 'package:liquid/src/rust/api/replica.dart';
import 'package:liquid/src/rust/api/workspace.dart';

final class LabWorkspace implements LiquidWorkspace {
  LabWorkspace._(this._server);

  final Process _server;
  final _files = Completer<String>();
  final _fonts = Queue<Completer<String>>();
  final _views = StreamController<BridgeAppView>();
  final frames = <int>[];
  final active = Stopwatch()..start();
  Map<String, Object?> style = const {};
  Completer<void> answered = Completer();

  static Future<LabWorkspace> start(String folder) async {
    final program = Platform.environment['APP_LAB']!;
    final server = await Process.start(program, ['serve', folder]);
    final workspace = LabWorkspace._(server);
    server.stderr.transform(utf8.decoder).listen(stderr.write);
    server.stdout
        .transform(utf8.decoder)
        .transform(const LineSplitter())
        .listen(workspace._said, onDone: workspace._ended);
    return workspace;
  }

  void stop() => _server.kill();

  void _said(String line) {
    active.reset();
    final said = jsonDecode(line) as Map<String, Object?>;
    final text = said['text']! as String;
    if (said['kind'] == 'files') return _files.complete(text);
    if (said['kind'] == 'fonts') return _fonts.removeFirst().complete(text);
    final kind = BridgeAppViewKind.values.byName(said['kind']! as String);
    if (text.startsWith('{"canvas":')) {
      final frame = jsonDecode(text) as Map<String, Object?>;
      if (frame['canvas'] case final int canvas) frames.add(canvas);
    }
    _views.add(BridgeAppView(kind: kind, text: text));
    if (!answered.isCompleted) answered.complete();
  }

  void _ended() {
    if (_files.isCompleted) {
      _views.add(
        const BridgeAppView(
          kind: BridgeAppViewKind.crashed,
          text: 'app_lab serve ended',
        ),
      );
    } else {
      _files.completeError('app_lab serve ended');
    }
  }

  @override
  Stream<BridgeAppView> openAppView({
    required int view,
    required String page,
    required String block,
    String? role,
  }) => _views.stream;

  @override
  Future<void> sendAppEvent({
    required int view,
    required int handlerId,
    required String value,
  }) async {
    if (handlerId == 0 && value.startsWith('{"op":"style"')) {
      style = jsonDecode(value) as Map<String, Object?>;
    }
    active.reset();
    _server.stdin.writeln('[$handlerId,$value]');
  }

  @override
  Future<String> appFiles({required String page, required String block}) =>
      _files.future;

  @override
  Future<BridgeAppFonts> appFonts({
    required String page,
    required String block,
    required List<String> files,
    required List<String> held,
  }) async {
    final answer = Completer<String>();
    _fonts.add(answer);
    final asked = {'op': 'fonts', 'files': files, 'held': held};
    _server.stdin.writeln('[0,${jsonEncode(asked)}]');
    final family = jsonDecode(await answer.future) as Map<String, Object?>;
    return BridgeAppFonts(
      key: family['key']! as String,
      fonts: [
        for (final font in family['fonts']! as List) base64Decode('$font'),
      ],
    );
  }

  @override
  Future<void> confirmAppView({
    required int view,
    required int applied,
  }) async {}

  @override
  Future<void> closeAppView({required int view}) async {}

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}
