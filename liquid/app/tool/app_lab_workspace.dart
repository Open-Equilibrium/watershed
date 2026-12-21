import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:liquid/src/rust/api/replica.dart';
import 'package:liquid/src/rust/api/workspace.dart';

final class LabWorkspace implements LiquidWorkspace {
  LabWorkspace._(this._server);

  final Process _server;
  final _files = Completer<String>();
  final _views = StreamController<BridgeAppView>();
  final frames = <int>[];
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

  void _said(String line) {
    final said = jsonDecode(line) as Map<String, Object?>;
    final text = said['text']! as String;
    if (said['kind'] == 'files') return _files.complete(text);
    final kind = BridgeAppViewKind.values.byName(said['kind']! as String);
    if (text.startsWith('{"canvas":')) {
      final frame = jsonDecode(text) as Map<String, Object?>;
      if (frame['canvas'] case final int canvas) frames.add(canvas);
    }
    _views.add(BridgeAppView(kind: kind, text: text));
    if (!answered.isCompleted) answered.complete();
  }

  void _ended() => _views.add(
    const BridgeAppView(
      kind: BridgeAppViewKind.crashed,
      text: 'app_lab serve ended',
    ),
  );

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
    _server.stdin.writeln('[$handlerId,$value]');
  }

  @override
  Future<String> appFiles({required String page, required String block}) =>
      _files.future;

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
