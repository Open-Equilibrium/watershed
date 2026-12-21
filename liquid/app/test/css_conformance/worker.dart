import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

typedef Answer = Map<String, Object?>;

final class AppWorker {
  AppWorker._(this._process) {
    _process.stdout.listen(_received);
  }

  final Process _process;
  final _answers = <Completer<Answer>>[];
  final _held = BytesBuilder();

  static Future<AppWorker> start() async {
    final target = Platform.environment['CARGO_TARGET_DIR'] ?? '../../target';
    final program = File('$target/debug/liquid-app-worker');
    if (!program.existsSync()) {
      throw StateError(
        'build the App worker first: cargo build -p liquid-app-runtime '
        '--features worker,unconfined-for-tests',
      );
    }
    return AppWorker._(
      await Process.start(program.absolute.path, const [
        '--confinement',
        'unconfined-for-tests',
      ]),
    );
  }

  bool get idle => _answers.isEmpty;

  void stop() => _process.kill();

  Future<Answer> ask(Answer request) {
    final body = utf8.encode(jsonEncode(request));
    _process.stdin
      ..add(Uint8List.sublistView(ByteData(4)..setUint32(0, body.length)))
      ..add(body);
    final answer = Completer<Answer>();
    _answers.add(answer);
    return answer.future;
  }

  Future<Answer> render(String method, List<Object?> args) =>
      ask({'op': 'render', 'view': 1, 'method': method, 'args': args});

  void _received(List<int> bytes) {
    _held.add(bytes);
    var held = _held.takeBytes();
    while (held.length >= 4) {
      final end = 4 + ByteData.sublistView(held).getUint32(0);
      if (held.length < end) break;
      final text = utf8.decode(Uint8List.sublistView(held, 4, end));
      held = held.sublist(end);
      _answers.removeAt(0).complete(jsonDecode(text) as Answer);
    }
    _held.add(held);
  }
}
